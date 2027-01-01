//! Microphone recording for the desktop recording panel (office-agent Phase 2).
//!
//! Owns the [`RecordingSessionDto`] lifecycle (idle → recording ⇄ paused →
//! done) and writes captured audio to `recordings/<ts>_<name>.wav` under the
//! app data dir. The capture itself is delegated to an injected
//! [`AudioRecorder`] so the state machine is unit-tested without audio
//! hardware; the real `cpal`-backed recorder lives behind the `audio` feature.
//!
//! Recordings are local-only — nothing is uploaded.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use deepagent_core::error::{CoreError, Result};

use crate::dto::RecordingSessionDto;

/// A non-blocking audio-chunk sink used by live transcription. Implementations
/// should enqueue quickly and leave inference to a worker thread.
pub type AudioChunkListener = std::sync::Arc<dyn Fn(&str, &[i16], u32) + Send + Sync>;

/// Abstracts the audio capture backend so the service is testable without a
/// microphone. The real implementation is [`CpalRecorder`] (feature `audio`).
pub trait AudioRecorder: Send + Sync {
    /// List human-readable input device names.
    fn list_input_devices(&self) -> Result<Vec<String>>;
    /// Start capturing to `output_path` (16kHz-ish mono WAV).
    fn start(&self, session_id: &str, output_path: &Path) -> Result<()>;
    /// Pause capture (samples dropped until resumed).
    fn pause(&self, session_id: &str) -> Result<()>;
    /// Resume capture.
    fn resume(&self, session_id: &str) -> Result<()>;
    /// Stop capture and finalize the WAV file.
    fn stop(&self, session_id: &str) -> Result<()>;
    /// Install a process-wide listener for captured PCM chunks. Recorders that
    /// do not support live capture may keep the default no-op implementation.
    fn set_chunk_listener(&self, _listener: Option<AudioChunkListener>) -> Result<()> {
        Ok(())
    }
}

/// An [`AudioRecorder`] that always errors — used when the `audio` feature is
/// off so the service still compiles and runs (capture is unavailable).
pub struct UnavailableRecorder;

impl AudioRecorder for UnavailableRecorder {
    fn list_input_devices(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn start(&self, _session_id: &str, _output_path: &Path) -> Result<()> {
        Err(CoreError::Other(
            "audio capture is not enabled in this build".to_string(),
        ))
    }
    fn pause(&self, _session_id: &str) -> Result<()> {
        Err(CoreError::Other("audio capture is not enabled".to_string()))
    }
    fn resume(&self, _session_id: &str) -> Result<()> {
        Err(CoreError::Other("audio capture is not enabled".to_string()))
    }
    fn stop(&self, _session_id: &str) -> Result<()> {
        Err(CoreError::Other("audio capture is not enabled".to_string()))
    }
}

/// Manages recording sessions and their on-disk WAV artifacts.
pub struct RecordingService {
    recordings_dir: PathBuf,
    recorder: std::sync::Arc<dyn AudioRecorder>,
    sessions: Mutex<HashMap<String, Session>>,
    counter: AtomicU64,
}

/// Internal per-session state (DTO + capture start instant).
struct Session {
    dto: RecordingSessionDto,
    started_instant: Option<std::time::Instant>,
    accumulated_ms: u64,
}

impl RecordingService {
    /// Build over `recordings_dir` (created on first use) with a recorder.
    pub fn new(
        recordings_dir: impl Into<PathBuf>,
        recorder: std::sync::Arc<dyn AudioRecorder>,
    ) -> Self {
        Self {
            recordings_dir: recordings_dir.into(),
            recorder,
            sessions: Mutex::new(HashMap::new()),
            counter: AtomicU64::new(0),
        }
    }

    /// List available input device names.
    pub fn list_input_devices(&self) -> Result<Vec<String>> {
        self.recorder.list_input_devices()
    }

    /// Route captured PCM chunks to the live transcription pipeline.
    pub fn set_audio_chunk_listener(&self, listener: Option<AudioChunkListener>) -> Result<()> {
        self.recorder.set_chunk_listener(listener)
    }

    /// The directory recordings (and exported artifacts) are written to.
    pub fn recordings_dir(&self) -> &std::path::Path {
        &self.recordings_dir
    }

    /// Start a new recording. `name` is sanitized into the file name. Returns
    /// the new session DTO (`status == "recording"`).
    pub fn start_recording(&self, name: &str) -> Result<RecordingSessionDto> {
        std::fs::create_dir_all(&self.recordings_dir)
            .map_err(|e| CoreError::Other(format!("create recordings dir: {e}")))?;

        let id = self.new_id();
        let stamp = file_stamp();
        let safe = sanitize(name);
        let file = format!("{stamp}_{safe}.wav");
        let path = self.recordings_dir.join(&file);

        self.recorder.start(&id, &path)?;

        let dto = RecordingSessionDto {
            id: id.clone(),
            status: "recording".to_string(),
            started_at: now_ms(),
            duration_ms: 0,
            audio_path: Some(path.to_string_lossy().into_owned()),
            transcript_path: None,
            error: None,
        };
        let mut map = self.sessions.lock().map_err(lock_err)?;
        map.insert(
            id,
            Session {
                dto: dto.clone(),
                started_instant: Some(std::time::Instant::now()),
                accumulated_ms: 0,
            },
        );
        Ok(dto)
    }

    /// Pause an in-progress recording.
    pub fn pause_recording(&self, session_id: &str) -> Result<RecordingSessionDto> {
        self.transition(session_id, "recording", "paused", |svc, s| {
            svc.recorder.pause(session_id)?;
            // Fold the active interval into the accumulated total.
            if let Some(start) = s.started_instant.take() {
                s.accumulated_ms += start.elapsed().as_millis() as u64;
            }
            Ok(())
        })
    }

    /// Resume a paused recording.
    pub fn resume_recording(&self, session_id: &str) -> Result<RecordingSessionDto> {
        self.transition(session_id, "paused", "recording", |svc, s| {
            svc.recorder.resume(session_id)?;
            s.started_instant = Some(std::time::Instant::now());
            Ok(())
        })
    }

    /// Stop recording and finalize the WAV. Sets `duration_ms` and leaves the
    /// session ready for transcription (`status == "done"`).
    pub fn stop_recording(&self, session_id: &str) -> Result<RecordingSessionDto> {
        let mut map = self.sessions.lock().map_err(lock_err)?;
        let s = map
            .get_mut(session_id)
            .ok_or_else(|| CoreError::Other(format!("unknown recording '{session_id}'")))?;
        if s.dto.status != "recording" && s.dto.status != "paused" {
            return Err(CoreError::Other(format!(
                "cannot stop a recording in state '{}'",
                s.dto.status
            )));
        }
        self.recorder.stop(session_id)?;
        if let Some(start) = s.started_instant.take() {
            s.accumulated_ms += start.elapsed().as_millis() as u64;
        }
        s.dto.duration_ms = s.accumulated_ms;
        s.dto.status = "done".to_string();
        Ok(s.dto.clone())
    }

    /// Mark a session as failed with a message.
    pub fn mark_error(&self, session_id: &str, message: &str) -> Result<()> {
        let mut map = self.sessions.lock().map_err(lock_err)?;
        if let Some(s) = map.get_mut(session_id) {
            s.dto.status = "error".to_string();
            s.dto.error = Some(message.to_string());
        }
        Ok(())
    }

    /// Set the transcript path + status once transcription completes.
    pub fn set_transcript(&self, session_id: &str, transcript_path: &str) -> Result<()> {
        let mut map = self.sessions.lock().map_err(lock_err)?;
        if let Some(s) = map.get_mut(session_id) {
            s.dto.transcript_path = Some(transcript_path.to_string());
        }
        Ok(())
    }

    /// Get a session DTO by id.
    pub fn session(&self, session_id: &str) -> Result<Option<RecordingSessionDto>> {
        let map = self.sessions.lock().map_err(lock_err)?;
        Ok(map.get(session_id).map(|s| s.dto.clone()))
    }

    /// The audio path for a session (used by transcription).
    pub fn audio_path(&self, session_id: &str) -> Result<Option<String>> {
        let map = self.sessions.lock().map_err(lock_err)?;
        Ok(map.get(session_id).and_then(|s| s.dto.audio_path.clone()))
    }

    /// Release a finished transient session (e.g. dictation). Artifact ownership
    /// stays with the caller; active capture must be stopped first.
    pub fn forget_finished(&self, session_id: &str) -> Result<()> {
        let mut sessions = self.sessions.lock().map_err(lock_err)?;
        if sessions
            .get(session_id)
            .is_some_and(|s| matches!(s.dto.status.as_str(), "recording" | "paused"))
        {
            return Err(CoreError::invalid("cannot forget active recording"));
        }
        sessions.remove(session_id);
        Ok(())
    }

    fn transition(
        &self,
        session_id: &str,
        from: &str,
        to: &str,
        f: impl FnOnce(&Self, &mut Session) -> Result<()>,
    ) -> Result<RecordingSessionDto> {
        let mut map = self.sessions.lock().map_err(lock_err)?;
        let s = map
            .get_mut(session_id)
            .ok_or_else(|| CoreError::Other(format!("unknown recording '{session_id}'")))?;
        if s.dto.status != from {
            return Err(CoreError::Other(format!(
                "cannot go {from}→{to} from state '{}'",
                s.dto.status
            )));
        }
        f(self, s)?;
        s.dto.status = to.to_string();
        Ok(s.dto.clone())
    }

    fn new_id(&self) -> String {
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        format!("rec-{}-{}", now_ms(), n)
    }
}

fn lock_err<T>(_e: T) -> CoreError {
    CoreError::Other("recording service lock poisoned".to_string())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// A filesystem-safe timestamp `YYYYMMDD_HHMMSS`-ish using Unix seconds (no
/// extra deps; uniqueness is ensured by the session counter in the file's
/// sibling name when needed).
fn file_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// Sanitize a user-provided recording name into a safe file component.
fn sanitize(name: &str) -> String {
    let trimmed = name.trim();
    let base = if trimmed.is_empty() {
        "recording"
    } else {
        trimmed
    };
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    cleaned.trim_matches('-').to_string()
}

// ---- cpal-backed recorder (behind the `audio` feature) --------------------

#[cfg(feature = "audio")]
pub use cpal_impl::{CpalRecorder, PrivateRecording};

#[cfg(feature = "audio")]
mod cpal_impl {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::{self, Sender};
    use std::sync::Arc;

    enum Ctl {
        Pause,
        Resume,
        Stop,
    }

    struct Handle {
        tx: Sender<Ctl>,
        thread: std::thread::JoinHandle<Result<()>>,
    }

    impl Handle {
        fn stop(self) -> Result<()> {
            let _ = self.tx.send(Ctl::Stop);
            self.thread
                .join()
                .map_err(|_| CoreError::Other("recorder thread panicked".into()))?
        }
    }

    /// Real microphone recorder using cpal + hound. Each session owns a
    /// dedicated thread that holds the (non-Send) cpal stream and writes mono
    /// i16 samples to a WAV file at the device's sample rate.
    pub struct CpalRecorder {
        handles: Mutex<HashMap<String, Handle>>,
        listener: Mutex<Option<AudioChunkListener>>,
    }

    impl Default for CpalRecorder {
        fn default() -> Self {
            Self {
                handles: Mutex::new(HashMap::new()),
                listener: Mutex::new(None),
            }
        }
    }

    impl CpalRecorder {
        pub fn new() -> Self {
            Self::default()
        }
    }

    impl AudioRecorder for CpalRecorder {
        fn list_input_devices(&self) -> Result<Vec<String>> {
            let host = cpal::default_host();
            let devices = host
                .input_devices()
                .map_err(|e| CoreError::Other(format!("enumerate input devices: {e}")))?;
            Ok(devices.filter_map(|d| d.name().ok()).collect())
        }

        fn start(&self, session_id: &str, output_path: &Path) -> Result<()> {
            let listener = self.listener.lock().map_err(lock_err)?.clone();
            self.start_inner(session_id, Some(output_path.to_path_buf()), listener, None)
        }

        fn pause(&self, session_id: &str) -> Result<()> {
            self.send(session_id, Ctl::Pause)
        }
        fn resume(&self, session_id: &str) -> Result<()> {
            self.send(session_id, Ctl::Resume)
        }
        fn stop(&self, session_id: &str) -> Result<()> {
            let handle = {
                let mut map = self.handles.lock().map_err(lock_err)?;
                map.remove(session_id)
            };
            if let Some(h) = handle {
                h.stop()?;
            }
            Ok(())
        }

        fn set_chunk_listener(&self, listener: Option<AudioChunkListener>) -> Result<()> {
            *self.listener.lock().map_err(lock_err)? = listener;
            Ok(())
        }
    }

    impl CpalRecorder {
        fn start_inner(
            &self,
            session_id: &str,
            path: Option<std::path::PathBuf>,
            listener: Option<AudioChunkListener>,
            cancel: Option<tokio_util::sync::CancellationToken>,
        ) -> Result<()> {
            let session_id_for_stream = session_id.to_string();
            let (tx, rx) = mpsc::channel::<Ctl>();
            let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();

            let thread = std::thread::spawn(move || {
                let paused = Arc::new(AtomicBool::new(false));
                let build = build_stream(
                    path.as_deref(),
                    paused.clone(),
                    listener,
                    session_id_for_stream,
                );
                let (stream, writer) = match build {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return Ok(());
                    }
                };
                // Device initialization may outlive a closed window. Do not start
                // the stream after the permission was revoked during setup.
                if cancel.as_ref().is_some_and(|token| token.is_cancelled()) {
                    let _ = ready_tx.send(Err(CoreError::Other("recording cancelled".into())));
                    return Ok(());
                }
                if let Err(e) = stream.play() {
                    let _ = writer.lock().map(|mut w| w.take());
                    let _ = ready_tx.send(Err(CoreError::Other(format!("stream play: {e}"))));
                    return Ok(());
                }
                let _ = ready_tx.send(Ok(()));
                // Block on control messages; drop the stream + finalize on Stop.
                loop {
                    match rx.recv() {
                        Ok(Ctl::Pause) => paused.store(true, Ordering::SeqCst),
                        Ok(Ctl::Resume) => paused.store(false, Ordering::SeqCst),
                        Ok(Ctl::Stop) | Err(_) => break,
                    }
                }
                drop(stream);
                let final_writer = writer.lock().map_err(lock_err)?.take();
                if let Some(w) = final_writer {
                    w.finalize()
                        .map_err(|e| CoreError::Other(format!("finalize recording WAV: {e}")))?;
                }
                Ok(())
            });

            // Wait for the thread to confirm the stream built/started.
            match ready_rx.recv() {
                Ok(Ok(())) => {
                    let mut map = self.handles.lock().map_err(lock_err)?;
                    map.insert(session_id.to_string(), Handle { tx, thread });
                    Ok(())
                }
                Ok(Err(e)) => Err(e),
                Err(_) => Err(CoreError::Other("recorder thread exited early".to_string())),
            }
        }

        fn send(&self, session_id: &str, ctl: Ctl) -> Result<()> {
            let map = self.handles.lock().map_err(lock_err)?;
            if let Some(h) = map.get(session_id) {
                h.tx.send(ctl)
                    .map_err(|e| CoreError::Other(format!("control send: {e}")))?;
            }
            Ok(())
        }
    }

    /// A separate device stream. No meeting registry, live event, transcript or WAV file.
    pub struct PrivateRecording {
        recorder: CpalRecorder,
        pcm: Arc<Mutex<PrivatePcm>>,
    }

    #[derive(Default)]
    struct PrivatePcm {
        rate: u32,
        samples: Vec<i16>,
        overflow: bool,
    }

    impl PrivatePcm {
        fn push(&mut self, chunk: &[i16], rate: u32) {
            self.rate = rate;
            if self.samples.len() + chunk.len() > rate as usize * 120 {
                self.overflow = true;
            } else if !self.overflow {
                self.samples.extend_from_slice(chunk);
            }
        }

        fn wav(&self) -> Result<Vec<u8>> {
            if self.overflow || self.samples.is_empty() {
                return Err(CoreError::Other(
                    "empty recording or voice input exceeds 120 seconds".into(),
                ));
            }
            let mut bytes = Vec::with_capacity(44 + self.samples.len() * 2);
            crate::speech_service::write_pcm(&mut bytes, &self.samples, self.rate)?;
            Ok(bytes)
        }
    }

    impl PrivateRecording {
        pub fn start(cancel: tokio_util::sync::CancellationToken) -> Result<Self> {
            if cancel.is_cancelled() {
                return Err(CoreError::Other("recording cancelled".into()));
            }
            let recorder = CpalRecorder::new();
            let pcm = Arc::new(Mutex::new(PrivatePcm::default()));
            let buffer = pcm.clone();
            recorder.start_inner(
                "private",
                None,
                Some(Arc::new(move |_, chunk, rate| {
                    if let Ok(mut pcm) = buffer.lock() {
                        pcm.push(chunk, rate);
                    }
                })),
                Some(cancel),
            )?;
            Ok(Self { recorder, pcm })
        }

        pub fn finish(self) -> Result<Vec<u8>> {
            self.recorder.stop("private")?;
            self.pcm.lock().map_err(lock_err)?.wav()
        }
    }

    impl Drop for PrivateRecording {
        fn drop(&mut self) {
            let _ = self.recorder.stop("private");
        }
    }

    #[test]
    fn skydive_private_pcm_is_bounded_and_produces_mono_wav() {
        let cancelled = tokio_util::sync::CancellationToken::new();
        cancelled.cancel();
        assert!(PrivateRecording::start(cancelled).is_err());
        let mut pcm = PrivatePcm::default();
        assert!(pcm.wav().is_err());
        pcm.push(&[12, -13], 16000);
        let bytes = pcm.wav().unwrap();
        let mut wav = hound::WavReader::new(bytes.as_slice()).unwrap();
        assert_eq!(wav.spec().sample_rate, 16000);
        assert_eq!(
            wav.samples::<i16>()
                .collect::<std::result::Result<Vec<_>, _>>()
                .unwrap(),
            [12, -13]
        );
        pcm.push(&[0; 121], 1);
        assert!(pcm.wav().is_err());
        assert_eq!(pcm.samples.len(), 2);
    }

    type SharedWriter = Arc<Mutex<Option<hound::WavWriter<std::io::BufWriter<std::fs::File>>>>>;

    /// Build a cpal input stream on the default device that downmixes to mono
    /// i16 and writes to a hound WAV at the device sample rate. Returns the
    /// stream (kept alive by the caller's thread) + the shared writer.
    fn build_stream(
        path: Option<&Path>,
        paused: Arc<AtomicBool>,
        listener: Option<AudioChunkListener>,
        session_id: String,
    ) -> Result<(cpal::Stream, SharedWriter)> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| CoreError::Other("no default input device (microphone)".to_string()))?;
        let config = device
            .default_input_config()
            .map_err(|e| CoreError::Other(format!("default input config: {e}")))?;
        let channels = config.channels() as usize;
        let sample_rate = config.sample_rate().0;

        let spec = hound::WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let writer = path
            .map(|path| hound::WavWriter::create(path, spec))
            .transpose()
            .map_err(|e| CoreError::Other(format!("create wav: {e}")))?;
        let writer: SharedWriter = Arc::new(Mutex::new(writer));

        let err_fn = |e| eprintln!("[recording] stream error: {e}");
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => {
                let w = writer.clone();
                let p = paused.clone();
                let l = listener.clone();
                let id = session_id.clone();
                device.build_input_stream(
                    &config.into(),
                    move |data: &[f32], _: &_| {
                        if p.load(Ordering::SeqCst) {
                            return;
                        }
                        if let Ok(mut guard) = w.lock() {
                            if guard.is_some() || l.is_some() {
                                let mut chunk = Vec::with_capacity(data.len() / channels.max(1));
                                for frame in data.chunks(channels) {
                                    let avg =
                                        frame.iter().copied().sum::<f32>() / channels.max(1) as f32;
                                    let s = (avg.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                                    if let Some(wr) = guard.as_mut() {
                                        let _ = wr.write_sample(s);
                                    }
                                    chunk.push(s);
                                }
                                if let Some(listener) = l.as_ref() {
                                    listener(&id, &chunk, sample_rate);
                                }
                            }
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let w = writer.clone();
                let p = paused.clone();
                let l = listener.clone();
                let id = session_id.clone();
                device.build_input_stream(
                    &config.into(),
                    move |data: &[i16], _: &_| {
                        if p.load(Ordering::SeqCst) {
                            return;
                        }
                        if let Ok(mut guard) = w.lock() {
                            if guard.is_some() || l.is_some() {
                                let mut chunk = Vec::with_capacity(data.len() / channels.max(1));
                                for frame in data.chunks(channels) {
                                    let sum: i32 = frame.iter().map(|&s| s as i32).sum();
                                    let avg = (sum / channels.max(1) as i32) as i16;
                                    if let Some(wr) = guard.as_mut() {
                                        let _ = wr.write_sample(avg);
                                    }
                                    chunk.push(avg);
                                }
                                if let Some(listener) = l.as_ref() {
                                    listener(&id, &chunk, sample_rate);
                                }
                            }
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let w = writer.clone();
                let p = paused.clone();
                let l = listener.clone();
                let id = session_id.clone();
                device.build_input_stream(
                    &config.into(),
                    move |data: &[u16], _: &_| {
                        if p.load(Ordering::SeqCst) {
                            return;
                        }
                        if let Ok(mut guard) = w.lock() {
                            if guard.is_some() || l.is_some() {
                                let mut chunk = Vec::with_capacity(data.len() / channels.max(1));
                                for frame in data.chunks(channels) {
                                    let sum: i32 = frame.iter().map(|&s| s as i32 - 32768).sum();
                                    let avg = (sum / channels.max(1) as i32) as i16;
                                    if let Some(wr) = guard.as_mut() {
                                        let _ = wr.write_sample(avg);
                                    }
                                    chunk.push(avg);
                                }
                                if let Some(listener) = l.as_ref() {
                                    listener(&id, &chunk, sample_rate);
                                }
                            }
                        }
                    },
                    err_fn,
                    None,
                )
            }
            other => {
                return Err(CoreError::Other(format!(
                    "unsupported sample format: {other:?}"
                )))
            }
        }
        .map_err(|e| CoreError::Other(format!("build input stream: {e}")))?;

        Ok((stream, writer))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn stop_waits_for_wav_finalization_and_reports_worker_errors() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("dictation.wav");
            let target = path.clone();
            let (tx, rx) = mpsc::channel();
            let thread = std::thread::spawn(move || {
                let mut writer = hound::WavWriter::create(
                    target,
                    hound::WavSpec {
                        channels: 1,
                        sample_rate: 16000,
                        bits_per_sample: 16,
                        sample_format: hound::SampleFormat::Int,
                    },
                )
                .unwrap();
                writer.write_sample(123_i16).unwrap();
                let _ = rx.recv();
                writer.finalize().unwrap();
                Ok(())
            });
            Handle { tx, thread }.stop().unwrap();
            assert_eq!(hound::WavReader::open(path).unwrap().duration(), 1);
            let (tx, _rx) = mpsc::channel();
            let thread =
                std::thread::spawn(|| Err(CoreError::Other("fixture finalization failure".into())));
            assert!(Handle { tx, thread }
                .stop()
                .unwrap_err()
                .to_string()
                .contains("fixture finalization failure"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A recorder that records control calls without touching audio hardware.
    #[derive(Default)]
    struct MockRecorder {
        calls: Mutex<Vec<String>>,
    }

    impl AudioRecorder for MockRecorder {
        fn list_input_devices(&self) -> Result<Vec<String>> {
            Ok(vec!["Mock Mic".to_string()])
        }
        fn start(&self, session_id: &str, _output_path: &Path) -> Result<()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("start:{session_id}"));
            Ok(())
        }
        fn pause(&self, session_id: &str) -> Result<()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("pause:{session_id}"));
            Ok(())
        }
        fn resume(&self, session_id: &str) -> Result<()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("resume:{session_id}"));
            Ok(())
        }
        fn stop(&self, session_id: &str) -> Result<()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("stop:{session_id}"));
            Ok(())
        }
    }

    fn service() -> (RecordingService, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let svc =
            RecordingService::new(dir.path().to_path_buf(), Arc::new(MockRecorder::default()));
        (svc, dir)
    }

    #[test]
    fn full_lifecycle_transitions() {
        let (svc, _d) = service();
        let started = svc.start_recording("Team Sync").unwrap();
        assert_eq!(started.status, "recording");
        assert!(started.audio_path.as_deref().unwrap().ends_with(".wav"));

        let paused = svc.pause_recording(&started.id).unwrap();
        assert_eq!(paused.status, "paused");

        let resumed = svc.resume_recording(&started.id).unwrap();
        assert_eq!(resumed.status, "recording");

        let done = svc.stop_recording(&started.id).unwrap();
        assert_eq!(done.status, "done");
    }

    #[test]
    fn cannot_pause_when_not_recording() {
        let (svc, _d) = service();
        let started = svc.start_recording("x").unwrap();
        svc.pause_recording(&started.id).unwrap();
        // Pausing an already-paused session is invalid.
        let err = svc.pause_recording(&started.id).unwrap_err();
        assert!(err.to_string().contains("cannot go"));
    }

    #[test]
    fn stop_requires_active_session() {
        let (svc, _d) = service();
        let err = svc.stop_recording("nope").unwrap_err();
        assert!(err.to_string().contains("unknown recording"));
    }

    #[test]
    fn transient_sessions_are_only_forgotten_after_capture_stops() {
        let (svc, _dir) = service();
        let session = svc.start_recording("dictation").unwrap();
        assert!(svc.forget_finished(&session.id).is_err());
        assert!(svc.session(&session.id).unwrap().is_some());
        svc.stop_recording(&session.id).unwrap();
        svc.forget_finished(&session.id).unwrap();
        assert!(svc.session(&session.id).unwrap().is_none());
        svc.forget_finished(&session.id).unwrap();
    }

    #[test]
    fn sanitize_makes_safe_names() {
        assert_eq!(sanitize("Team Sync 2026/06"), "Team-Sync-2026-06");
        assert_eq!(sanitize("   "), "recording");
        assert_eq!(sanitize("a.b.c"), "a-b-c");
    }

    #[test]
    fn mark_error_sets_status() {
        let (svc, _d) = service();
        let s = svc.start_recording("x").unwrap();
        svc.mark_error(&s.id, "device lost").unwrap();
        let cur = svc.session(&s.id).unwrap().unwrap();
        assert_eq!(cur.status, "error");
        assert_eq!(cur.error.as_deref(), Some("device lost"));
    }
}
