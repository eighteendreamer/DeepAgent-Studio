//! Speech transcription + meeting-minutes generation (office-agent Phase 2).
//!
//! Transcription uses the managed Sherpa-ONNX sidecar. The model file and
//! engine binary are runtime assets resolved via [`RuntimeService`] (downloaded
//! on demand) — never bundled.
//!
//! Meeting minutes are produced by the system LLM via [`ChatService`], turning
//! a transcript into a structured document outline.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::{mpsc, Arc};
use tokio_util::sync::CancellationToken;

use deepagent_core::error::{CoreError, Result};
use deepagent_models::ReasoningEffort;
use deepagent_persistence::Database;

use crate::chat_service::ChatService;
use crate::dto::{LiveTranscriptUpdateDto, TranscriptDocumentDto, TranscriptSegmentDto};
use crate::recording_service::AudioChunkListener;
use crate::runtime_service::RuntimeService;

/// The capability id a speech model provides (matches the runtime registry).
const SPEECH_MODEL_CAPABILITY: &str = "speech-model";
const SPEECH_ENGINE_CAPABILITY: &str = "speech-engine";
const SPEECH_VAD_CAPABILITY: &str = "speech-vad";
const SPEECH_SPEAKER_CAPABILITY: &str = "speech-speaker";
const SPEECH_SPEAKER_SEGMENTATION_CAPABILITY: &str = "speech-speaker-segmentation";
/// Default managed resources for the local SenseVoice pipeline.
const DEFAULT_MODEL_ID: &str = "speech-sensevoice-small";
const DEFAULT_ENGINE_ID: &str = "speech-sherpa-onnx";
const DEFAULT_TRANSCRIPTION_LANGUAGE: &str = "zh";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// System prompt steering the LLM to produce a structured meeting-minutes doc.
const MINUTES_SYSTEM_PROMPT: &str = "你是会议纪要助手。根据用户提供的录音转写，整理成结构化的中文会议纪要。\
直接输出 Markdown 正文，使用二级标题组织会议主题、会议时间、参会人、会议摘要、关键决策、待办事项和风险问题。\
缺失内容写“（无）”，多条决策和待办事项使用列表。不要使用包裹全文的代码块，不要附上转写原文，不要编造事实。";

/// Abstracts the transcription engine so the service is testable and so the
/// native inference runtime remains an on-demand resource.
pub trait TranscriptionEngine: Send + Sync {
    /// Transcribe `wav_path` using the model at `model_path`.
    fn transcribe(
        &self,
        wav_path: &Path,
        model_path: &Path,
        engine_dir: Option<&Path>,
    ) -> Result<Vec<TranscriptSegmentDto>>;

    /// Optional recognition context. Existing engines remain compatible.
    fn transcribe_with_prompt(
        &self,
        wav_path: &Path,
        model_path: &Path,
        engine_dir: Option<&Path>,
        _prompt: &str,
    ) -> Result<Vec<TranscriptSegmentDto>> {
        self.transcribe(wav_path, model_path, engine_dir)
    }
}

/// Engine used when speech support is unavailable in a build.
pub struct UnavailableEngine;

impl TranscriptionEngine for UnavailableEngine {
    fn transcribe(
        &self,
        _wav_path: &Path,
        _model_path: &Path,
        _engine_dir: Option<&Path>,
    ) -> Result<Vec<TranscriptSegmentDto>> {
        Err(CoreError::Other(
            "speech transcription engine is not enabled in this build".to_string(),
        ))
    }
}

/// Sherpa-ONNX offline SenseVoice runner. The runtime archive contains the
/// executable and shared libraries, while the SenseVoice model is managed as a
/// separate resource so users can update either independently.
pub struct SherpaOnnxEngine;

impl SherpaOnnxEngine {
    pub fn new() -> Self {
        Self
    }
}

impl Default for SherpaOnnxEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn sherpa_command(
    wav_path: &Path,
    model_path: &Path,
    engine_dir: Option<&Path>,
) -> Result<Command> {
    let engine_dir = engine_dir.ok_or_else(|| {
        CoreError::Other(format!(
            "speech engine not installed — download runtime '{DEFAULT_ENGINE_ID}' first"
        ))
    })?;
    let exe = find_sherpa_cli(engine_dir).ok_or_else(|| {
        CoreError::Other(format!(
            "Sherpa-ONNX executable missing under {} — reinstall '{DEFAULT_ENGINE_ID}'",
            engine_dir.display()
        ))
    })?;
    let model_file = find_model_file(model_path).ok_or_else(|| {
        CoreError::Other(format!(
            "SenseVoice model file missing under {} — reinstall '{DEFAULT_MODEL_ID}'",
            model_path.display()
        ))
    })?;
    let tokens = model_file
        .parent()
        .and_then(|p| {
            let candidate = p.join("tokens.txt");
            candidate.is_file().then_some(candidate)
        })
        .ok_or_else(|| CoreError::Other("SenseVoice tokens.txt is missing".to_string()))?;
    let mut cmd = Command::new(&exe);
    cmd.arg(format!("--tokens={}", tokens.display()))
        .arg(format!("--sense-voice-model={}", model_file.display()))
        .arg("--num-threads=1")
        .arg("--debug=0")
        .arg(wav_path)
        .current_dir(exe.parent().unwrap_or(engine_dir));
    configure_hidden_process(&mut cmd);
    Ok(cmd)
}

impl TranscriptionEngine for SherpaOnnxEngine {
    fn transcribe(
        &self,
        wav_path: &Path,
        model_path: &Path,
        engine_dir: Option<&Path>,
    ) -> Result<Vec<TranscriptSegmentDto>> {
        let mut cmd = sherpa_command(wav_path, model_path, engine_dir)?;
        let output = cmd
            .output()
            .map_err(|e| CoreError::Other(format!("run sherpa-onnx: {e}")))?;
        if !output.status.success() {
            return Err(CoreError::Other(format!(
                "sherpa-onnx failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        parse_sherpa_output(&String::from_utf8_lossy(&output.stdout))
    }
}

/// `whisper.cpp` command-line sidecar engine.
pub struct WhisperSidecarEngine;

impl WhisperSidecarEngine {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WhisperSidecarEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TranscriptionEngine for WhisperSidecarEngine {
    fn transcribe(
        &self,
        wav_path: &Path,
        model_path: &Path,
        engine_dir: Option<&Path>,
    ) -> Result<Vec<TranscriptSegmentDto>> {
        self.transcribe_with_prompt(wav_path, model_path, engine_dir, "")
    }

    fn transcribe_with_prompt(
        &self,
        wav_path: &Path,
        model_path: &Path,
        engine_dir: Option<&Path>,
        prompt: &str,
    ) -> Result<Vec<TranscriptSegmentDto>> {
        let engine_dir = engine_dir.ok_or_else(|| {
            CoreError::Other(
                "speech engine not installed — download runtime 'whisper-cli' first".to_string(),
            )
        })?;
        let exe = find_whisper_cli(engine_dir).ok_or_else(|| {
            CoreError::Other(format!(
                "speech engine executable missing under {} — reinstall 'whisper-cli'",
                engine_dir.display()
            ))
        })?;
        let out_base = std::env::temp_dir().join(format!(
            "deepagent-whisper-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or_default()
        ));
        let mut cmd = Command::new(&exe);
        cmd.arg("-m")
            .arg(model_path)
            .arg("-f")
            .arg(wav_path)
            .arg("-oj")
            .arg("-ojf")
            .arg("-of")
            .arg(&out_base)
            .arg("-np")
            .arg("-l")
            .arg(DEFAULT_TRANSCRIPTION_LANGUAGE)
            .current_dir(exe.parent().unwrap_or(engine_dir));
        configure_hidden_process(&mut cmd);
        // whisper.cpp CLI's documented initial-context flag, not a shell command.
        if !prompt.is_empty() {
            cmd.arg("--prompt").arg(prompt);
        }
        let output = cmd
            .output()
            .map_err(|e| CoreError::Other(format!("run whisper-cli: {e}")))?;
        if !output.status.success() {
            return Err(CoreError::Other(format!(
                "whisper-cli failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let json_path = out_base.with_extension("json");
        let json = std::fs::read_to_string(&json_path)
            .map_err(|e| CoreError::Other(format!("read whisper json: {e}")))?;
        let _ = std::fs::remove_file(&json_path);
        parse_whisper_json(&json)
    }
}

fn configure_hidden_process(_cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Transcription + meeting-minutes service.
pub struct SpeechService {
    engine: Arc<dyn TranscriptionEngine>,
    runtime: Arc<RuntimeService>,
    chat: Arc<ChatService>,
    database: Arc<Database>,
}

impl SpeechService {
    /// Build over a transcription engine, the runtime manager (to locate the
    /// model), and the chat service (to generate minutes).
    pub fn new(
        engine: Arc<dyn TranscriptionEngine>,
        runtime: Arc<RuntimeService>,
        chat: Arc<ChatService>,
        database: Arc<Database>,
    ) -> Self {
        Self {
            engine,
            runtime,
            chat,
            database,
        }
    }

    /// True when a speech model is installed (so transcription can run without
    /// first prompting a download).
    pub fn model_installed(&self) -> bool {
        self.runtime.resolve(SPEECH_MODEL_CAPABILITY).is_some()
    }

    /// The runtime id to install when the model is missing.
    pub fn required_model_id(&self) -> &'static str {
        DEFAULT_MODEL_ID
    }

    /// True when the local Sherpa-ONNX sidecar engine is installed.
    pub fn engine_installed(&self) -> bool {
        self.runtime.resolve(SPEECH_ENGINE_CAPABILITY).is_some()
    }

    /// The runtime id to install when the sidecar engine is missing.
    pub fn required_engine_id(&self) -> &'static str {
        DEFAULT_ENGINE_ID
    }

    pub fn vad_installed(&self) -> bool {
        self.runtime.resolve(SPEECH_VAD_CAPABILITY).is_some()
    }

    pub fn speaker_installed(&self) -> bool {
        self.runtime.resolve(SPEECH_SPEAKER_CAPABILITY).is_some()
    }

    /// True when the Pyannote segmentation model used by speaker diarization
    /// is installed. CAM++ supplies embeddings, while Pyannote finds speaking
    /// intervals that are clustered into anonymous speakers.
    pub fn speaker_segmentation_installed(&self) -> bool {
        self.runtime
            .resolve(SPEECH_SPEAKER_SEGMENTATION_CAPABILITY)
            .is_some()
    }

    /// Transcribe a WAV file to timestamped segments, writing the result next
    /// to the audio as `<stem>_转写.json`. Errors clearly when the model is not
    /// installed (so the UI can offer to download it) or the engine is absent.
    pub fn transcribe_file(&self, wav_path: &str) -> Result<Vec<TranscriptSegmentDto>> {
        self.transcribe_file_with_prompt(wav_path, "")
    }

    /// Transcribe an already materialized WAV without persisting a sidecar
    /// transcript. Used by the incremental live worker.
    pub fn transcribe_wav_segments(&self, wav_path: &Path) -> Result<Vec<TranscriptSegmentDto>> {
        let model_dir = self
            .runtime
            .resolve(SPEECH_MODEL_CAPABILITY)
            .ok_or_else(|| {
                CoreError::Other(format!(
                    "speech model not installed — download runtime '{DEFAULT_MODEL_ID}' first"
                ))
            })?;
        let engine_dir = self.runtime.resolve(SPEECH_ENGINE_CAPABILITY);
        self.engine
            .transcribe(wav_path, &model_dir, engine_dir.as_deref())
    }

    /// The offline CLI needs a seekable WAV on all platforms. Reap it before
    /// returning so a cancelled draft can immediately remove its temporary file.
    pub async fn transcribe_draft_wav(
        &self,
        path: &Path,
        cancel: &CancellationToken,
    ) -> Result<Vec<TranscriptSegmentDto>> {
        let model = self
            .runtime
            .resolve(SPEECH_MODEL_CAPABILITY)
            .ok_or_else(|| CoreError::Other("speech model missing".into()))?;
        let engine = self.runtime.resolve(SPEECH_ENGINE_CAPABILITY);
        let command = sherpa_command(path, &model, engine.as_deref())?;
        run_draft_recognizer(command, cancel).await
    }

    /// Feed a one-shot local recognizer without creating recording or transcript files.
    #[cfg(feature = "audio")]
    pub async fn transcribe_private(
        &self,
        wav: Vec<u8>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<String> {
        let model = self
            .runtime
            .resolve(SPEECH_MODEL_CAPABILITY)
            .ok_or_else(|| CoreError::Other(format!("speech model missing: {DEFAULT_MODEL_ID}")))?;
        let engine = self.runtime.resolve(SPEECH_ENGINE_CAPABILITY);
        run_private_speech(wav, cancel, |path| {
            sherpa_command(path, &model, engine.as_deref())
        })
        .await
    }

    /// Reuses the managed engine/model for short desktop dictation vocabulary.
    pub fn transcribe_file_with_prompt(
        &self,
        wav_path: &str,
        prompt: &str,
    ) -> Result<Vec<TranscriptSegmentDto>> {
        let model_dir = self
            .runtime
            .resolve(SPEECH_MODEL_CAPABILITY)
            .ok_or_else(|| {
                CoreError::Other(format!(
                    "speech model not installed — download runtime '{DEFAULT_MODEL_ID}' first"
                ))
            })?;
        if !model_dir.exists() {
            return Err(CoreError::Other(format!(
                "speech model file missing at {} — reinstall '{DEFAULT_MODEL_ID}'",
                model_dir.display()
            )));
        }

        let engine_dir = self.runtime.resolve(SPEECH_ENGINE_CAPABILITY);
        let segments = self.engine.transcribe_with_prompt(
            Path::new(wav_path),
            &model_dir,
            engine_dir.as_deref(),
            prompt,
        )?;
        let segments = self.attach_speakers(Path::new(wav_path), segments);

        // Persist alongside the audio: <stem>_转写.json
        let transcript_path = transcript_path_for(wav_path);
        let duration_ms = segments.last().map(|s| s.end_ms).unwrap_or(0);
        let document = TranscriptDocumentDto {
            version: "transcript.v1".to_string(),
            language: "zh".to_string(),
            duration_ms,
            segments: segments.clone(),
        };
        let json = serde_json::to_string_pretty(&document)
            .map_err(|e| CoreError::Other(format!("serialize transcript: {e}")))?;
        std::fs::write(&transcript_path, json)
            .map_err(|e| CoreError::Other(format!("write transcript: {e}")))?;

        Ok(segments)
    }

    fn attach_speakers(
        &self,
        wav_path: &Path,
        mut transcript: Vec<TranscriptSegmentDto>,
    ) -> Vec<TranscriptSegmentDto> {
        let Ok(diarization) = self.diarize_file(wav_path) else {
            return transcript;
        };
        for segment in &mut transcript {
            let Some((_, speaker)) = diarization
                .iter()
                .filter_map(|candidate| {
                    let overlap_start = segment.start_ms.max(candidate.start_ms);
                    let overlap_end = segment.end_ms.min(candidate.end_ms);
                    (overlap_end > overlap_start)
                        .then_some((overlap_end - overlap_start, candidate.speaker))
                })
                .max_by_key(|(overlap, _)| *overlap)
            else {
                continue;
            };
            segment.speaker = Some(format!("Speaker {}", speaker + 1));
        }
        transcript
    }

    fn diarize_file(&self, wav_path: &Path) -> Result<Vec<DiarizationSegment>> {
        let engine_dir = self
            .runtime
            .resolve(SPEECH_ENGINE_CAPABILITY)
            .ok_or_else(|| CoreError::Other("speech engine is not installed".to_string()))?;
        let speaker_dir = self
            .runtime
            .resolve(SPEECH_SPEAKER_CAPABILITY)
            .ok_or_else(|| {
                CoreError::Other("speaker embedding model is not installed".to_string())
            })?;
        let segmentation_dir = self
            .runtime
            .resolve(SPEECH_SPEAKER_SEGMENTATION_CAPABILITY)
            .ok_or_else(|| {
                CoreError::Other("speaker segmentation model is not installed".to_string())
            })?;
        let exe = find_sherpa_speaker_cli(&engine_dir).ok_or_else(|| {
            CoreError::Other("Sherpa speaker diarization executable is missing".to_string())
        })?;
        let segmentation_model =
            find_named_file(&segmentation_dir, "model.onnx").ok_or_else(|| {
                CoreError::Other("Pyannote segmentation model.onnx is missing".to_string())
            })?;
        let embedding_model = find_named_file(&speaker_dir, "campplus.onnx")
            .ok_or_else(|| CoreError::Other("CAM++ campplus.onnx is missing".to_string()))?;

        let mut command = Command::new(&exe);
        command
            .arg(format!(
                "--segmentation.pyannote-model={}",
                segmentation_model.display()
            ))
            .arg(format!("--embedding.model={}", embedding_model.display()))
            .arg("--clustering.cluster-threshold=0.5")
            .arg(wav_path)
            .current_dir(exe.parent().unwrap_or(&engine_dir));
        configure_hidden_process(&mut command);
        let output = command
            .output()
            .map_err(|error| CoreError::Other(format!("run speaker diarization: {error}")))?;
        if !output.status.success() {
            return Err(CoreError::Other(format!(
                "speaker diarization failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        parse_diarization_output(&String::from_utf8_lossy(&output.stdout))
    }

    /// Generate a structured Markdown meeting-minutes document from a transcript
    /// (plain text or the joined segment text) via the system LLM.
    pub async fn generate_meeting_minutes(&self, transcript: &str) -> Result<String> {
        self.generate_meeting_minutes_streaming(transcript, |_| {})
            .await
    }

    /// Generate meeting minutes while forwarding each model output fragment to
    /// the caller. The returned string remains the authoritative final output.
    pub async fn generate_meeting_minutes_streaming<F>(
        &self,
        transcript: &str,
        on_token: F,
    ) -> Result<String>
    where
        F: FnMut(&str) + Send + 'static,
    {
        if transcript.trim().is_empty() {
            return Err(CoreError::invalid("transcript is empty"));
        }
        let user_prompt =
            format!("以下是会议录音的转写内容，请整理成结构化会议纪要：\n\n{transcript}");
        self.chat
            .run_review_streaming(
                MINUTES_SYSTEM_PROMPT,
                &user_prompt,
                ReasoningEffort::High,
                3000,
                on_token,
            )
            .await
    }

    /// Persist the generated minutes and its source transcript in the shared
    /// SQLite database. The recording path is the stable identity because a
    /// recording can be regenerated without creating duplicate rows.
    pub fn save_meeting_minutes(
        &self,
        recording_path: &str,
        transcript: &str,
        markdown: &str,
    ) -> Result<()> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or_default();
        self.database
            .with_conn(|connection| {
                connection
                    .execute(
                        "INSERT INTO meeting_minutes (recording_path, transcript, markdown, created_at, updated_at)\
                         VALUES (?1, ?2, ?3, ?4, ?4)\
                         ON CONFLICT(recording_path) DO UPDATE SET transcript = excluded.transcript,\
                         markdown = excluded.markdown, updated_at = excluded.updated_at",
                        rusqlite::params![recording_path, transcript, markdown, now],
                    )
                    .map_err(|error| CoreError::Persistence(error.to_string()))?;
                Ok(())
            })
    }
}

#[derive(Debug, Clone, Copy)]
struct DiarizationSegment {
    start_ms: u64,
    end_ms: u64,
    speaker: u32,
}

/// Background worker that receives PCM chunks from the recorder and emits a
/// refreshed transcript every few seconds. The audio callback only performs a
/// bounded channel send and never starts model inference.
pub struct LiveTranscriptionWorker {
    tx: mpsc::Sender<LiveChunk>,
}

struct LiveChunk {
    session_id: String,
    samples: Vec<i16>,
    sample_rate: u32,
}

impl LiveTranscriptionWorker {
    pub fn new(
        speech: Arc<SpeechService>,
        on_update: Arc<dyn Fn(LiveTranscriptUpdateDto) + Send + Sync>,
    ) -> Self {
        Self::spawn(on_update, CancellationToken::new(), move |path| {
            speech.transcribe_wav_segments(path)
        })
    }

    /// Stop preview inference when finishing a draft, even if there are still
    /// microphone chunks queued. Meetings keep their existing engine.
    pub fn for_draft(
        speech: Arc<SpeechService>,
        cancel: CancellationToken,
        on_update: Arc<dyn Fn(LiveTranscriptUpdateDto) + Send + Sync>,
    ) -> Self {
        let runtime = tokio::runtime::Handle::current();
        Self::spawn(on_update, cancel.clone(), move |path| {
            runtime.block_on(speech.transcribe_draft_wav(path, &cancel))
        })
    }

    fn spawn(
        on_update: Arc<dyn Fn(LiveTranscriptUpdateDto) + Send + Sync>,
        cancel: CancellationToken,
        recognize: impl Fn(&Path) -> Result<Vec<TranscriptSegmentDto>> + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<LiveChunk>();
        std::thread::Builder::new()
            .name("deepagent-live-transcription".to_string())
            .spawn(move || {
                let mut buffers: HashMap<String, LiveBuffer> = HashMap::new();
                while let Ok(chunk) = rx.recv() {
                    if cancel.is_cancelled() {
                        break;
                    }
                    let buffer =
                        buffers
                            .entry(chunk.session_id.clone())
                            .or_insert_with(|| LiveBuffer {
                                sample_rate: chunk.sample_rate,
                                samples: Vec::new(),
                                last_flush: std::time::Instant::now(),
                            });
                    buffer.sample_rate = chunk.sample_rate;
                    buffer.samples.extend(chunk.samples);
                    if buffer.last_flush.elapsed() >= std::time::Duration::from_secs(3) {
                        if let Ok(segments) = transcribe_live_buffer(&recognize, buffer) {
                            on_update(LiveTranscriptUpdateDto {
                                session_id: chunk.session_id,
                                segments,
                            });
                        }
                        buffer.last_flush = std::time::Instant::now();
                    }
                }
            })
            .expect("spawn live transcription worker");
        Self { tx }
    }

    pub fn listener(&self) -> AudioChunkListener {
        let tx = self.tx.clone();
        Arc::new(move |session_id, samples, sample_rate| {
            let _ = tx.send(LiveChunk {
                session_id: session_id.to_string(),
                samples: samples.to_vec(),
                sample_rate,
            });
        })
    }
}

struct LiveBuffer {
    sample_rate: u32,
    samples: Vec<i16>,
    last_flush: std::time::Instant,
}

fn transcribe_live_buffer(
    recognize: impl FnOnce(&Path) -> Result<Vec<TranscriptSegmentDto>>,
    buffer: &LiveBuffer,
) -> Result<Vec<TranscriptSegmentDto>> {
    if buffer.samples.is_empty() {
        return Ok(Vec::new());
    }
    let dir = tempfile::tempdir()
        .map_err(|e| CoreError::Other(format!("create speech preview directory: {e}")))?;
    let path = dir.path().join("preview.wav");
    let samples = resample_to_16k(&buffer.samples, buffer.sample_rate);
    write_pcm_wav(&path, &samples, 16_000)?;
    recognize(&path)
}

async fn run_draft_recognizer(
    command: Command,
    cancel: &CancellationToken,
) -> Result<Vec<TranscriptSegmentDto>> {
    use std::process::Stdio;
    use tokio::io::AsyncReadExt;
    let cancelled = || CoreError::Other("dictation cancelled".into());
    if cancel.is_cancelled() {
        return Err(cancelled());
    }
    let mut child = tokio::process::Command::from(command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| CoreError::Other(format!("start local recognizer: {e}")))?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut bytes = Vec::new();
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(cancelled()),
        _ = tokio::time::sleep(std::time::Duration::from_secs(90)) =>
            Err(CoreError::Other("dictation timed out".into())),
        result = async { tokio::try_join!(child.wait(), stdout.read_to_end(&mut bytes)) } =>
            result.map_err(|e| CoreError::Other(format!("read local recognizer: {e}"))),
    };
    match result {
        Ok((status, _)) if status.success() => {
            parse_sherpa_output(&String::from_utf8_lossy(&bytes))
        }
        Ok(_) => Err(CoreError::Other("local recognizer failed".into())),
        Err(error) => {
            let _ = child.kill().await;
            Err(error)
        }
    }
}

fn resample_to_16k(samples: &[i16], sample_rate: u32) -> Vec<i16> {
    if sample_rate == 16_000 || samples.is_empty() {
        return samples.to_vec();
    }
    let target_len = ((samples.len() as u64 * 16_000) / sample_rate.max(1) as u64) as usize;
    (0..target_len.max(1))
        .map(|index| {
            let source = index as f64 * sample_rate as f64 / 16_000.0;
            let left = (source.floor() as usize).min(samples.len() - 1);
            let right = (left + 1).min(samples.len() - 1);
            let ratio = source - left as f64;
            (samples[left] as f64 * (1.0 - ratio) + samples[right] as f64 * ratio) as i16
        })
        .collect()
}

#[cfg(feature = "audio")]
async fn run_private_speech(
    wav: Vec<u8>,
    cancel: tokio_util::sync::CancellationToken,
    command: impl FnOnce(&Path) -> Result<Command>,
) -> Result<String> {
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[cfg(windows)]
    let path = format!(r"\\.\pipe\das-skydive-{}.wav", uuid::Uuid::new_v4());
    #[cfg(windows)]
    let mut pipe = tokio::net::windows::named_pipe::ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&path)
        .map_err(|e| CoreError::Other(format!("speech pipe: {e}")))?;
    #[cfg(not(windows))]
    let path = "/dev/stdin";
    let mut cmd = tokio::process::Command::from(command(Path::new(&path))?);
    if cancel.is_cancelled() {
        return Err(CoreError::Other("dictation cancelled".into()));
    }
    let mut child = cmd
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| CoreError::Other(format!("start local recognizer: {e}")))?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    #[cfg(windows)]
    let pid = child.id();
    #[cfg(not(windows))]
    let mut pipe = child.stdin.take().expect("piped stdin");
    let feed = async {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            pipe.connect().await?;
            let mut client = 0;
            // SAFETY: the server owns this open pipe and client is a writable DWORD.
            let ok = unsafe {
                windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId(
                    pipe.as_raw_handle(),
                    &mut client,
                )
            };
            if ok == 0 || Some(client) != pid {
                return Err(std::io::Error::other("unexpected speech pipe client"));
            }
        }
        pipe.write_all(&wav).await?;
        #[cfg(not(windows))]
        pipe.shutdown().await?;
        Ok::<_, std::io::Error>(())
    };
    let mut output = Vec::new();
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(std::io::Error::other("dictation cancelled")),
        _ = tokio::time::sleep(std::time::Duration::from_secs(90)) => Err(std::io::Error::other("dictation timed out")),
        result = async {tokio::try_join!(feed, stdout.read_to_end(&mut output), async {
            if !child.wait().await?.success() {return Err(std::io::Error::other("local recognizer failed"));}
            Ok(())
        })} => result,
    };
    if let Err(error) = result {
        let _ = child.kill().await;
        return Err(CoreError::Other(error.to_string()));
    }
    Ok(parse_sherpa_output(&String::from_utf8_lossy(&output))?
        .into_iter()
        .map(|segment| segment.text)
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned())
}

fn write_pcm_wav(path: &Path, samples: &[i16], sample_rate: u32) -> Result<()> {
    let file = std::fs::File::create(path)
        .map_err(|e| CoreError::Other(format!("create live wav: {e}")))?;
    let mut writer = std::io::BufWriter::new(file);
    write_pcm(&mut writer, samples, sample_rate)?;
    std::io::Write::flush(&mut writer).map_err(|e| CoreError::Other(format!("flush live wav: {e}")))
}

pub(crate) fn write_pcm(
    mut file: impl std::io::Write,
    samples: &[i16],
    sample_rate: u32,
) -> Result<()> {
    let data_len = std::mem::size_of_val(samples) as u32;
    file.write_all(b"RIFF")
        .and_then(|_| file.write_all(&(36 + data_len).to_le_bytes()))
        .and_then(|_| file.write_all(b"WAVEfmt "))
        .and_then(|_| file.write_all(&16_u32.to_le_bytes()))
        .and_then(|_| file.write_all(&1_u16.to_le_bytes()))
        .and_then(|_| file.write_all(&1_u16.to_le_bytes()))
        .and_then(|_| file.write_all(&sample_rate.to_le_bytes()))
        .and_then(|_| file.write_all(&(sample_rate * 2).to_le_bytes()))
        .and_then(|_| file.write_all(&2_u16.to_le_bytes()))
        .and_then(|_| file.write_all(&16_u16.to_le_bytes()))
        .and_then(|_| file.write_all(b"data"))
        .and_then(|_| file.write_all(&data_len.to_le_bytes()))
        .map_err(|e| CoreError::Other(format!("write live wav header: {e}")))?;
    for sample in samples {
        file.write_all(&sample.to_le_bytes())
            .map_err(|e| CoreError::Other(format!("write live wav samples: {e}")))?;
    }
    Ok(())
}

/// Export the canonical transcript beside the recording in a user-selected
/// interchange format. Old array-shaped JSON files are accepted for migration.
pub fn export_transcript_file(wav_path: &str, format: &str) -> Result<String> {
    let path = transcript_path_for(wav_path);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| CoreError::Other(format!("read transcript: {e}")))?;
    let document = parse_transcript_document(&raw)?;
    let normalized = format.trim().to_ascii_lowercase();
    let output = match normalized.as_str() {
        "json" => serde_json::to_string_pretty(&document)
            .map_err(|e| CoreError::Other(format!("serialize transcript: {e}")))?,
        "txt" => document
            .segments
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        "md" | "markdown" => document
            .segments
            .iter()
            .map(|s| {
                format!(
                    "- **{}** `{}` {}",
                    s.speaker.as_deref().unwrap_or("Speaker 1"),
                    format_timestamp(s.start_ms),
                    s.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        "srt" => document
            .segments
            .iter()
            .enumerate()
            .map(|(i, s)| {
                format!(
                    "{}\n{} --> {}\n{}\n",
                    i + 1,
                    format_srt_timestamp(s.start_ms),
                    format_srt_timestamp(s.end_ms),
                    s.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        "vtt" => format!(
            "WEBVTT\n\n{}",
            document
                .segments
                .iter()
                .map(|s| format!(
                    "{} --> {}\n{}\n",
                    format_vtt_timestamp(s.start_ms),
                    format_vtt_timestamp(s.end_ms),
                    s.text
                ))
                .collect::<Vec<_>>()
                .join("\n")
        ),
        _ => return Err(CoreError::invalid("unsupported transcript format")),
    };
    let ext = if normalized == "markdown" {
        "md"
    } else {
        normalized.as_str()
    };
    let output_path = path.with_file_name(format!(
        "{}_导出.{ext}",
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("recording")
    ));
    std::fs::write(&output_path, output)
        .map_err(|e| CoreError::Other(format!("write transcript export: {e}")))?;
    Ok(output_path.to_string_lossy().into_owned())
}

/// Compute the transcript JSON path next to a WAV file: `<stem>_转写.json`.
fn transcript_path_for(wav_path: &str) -> std::path::PathBuf {
    let p = Path::new(wav_path);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "recording".to_string());
    let parent = p.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    parent.join(format!("{stem}_转写.json"))
}

fn find_whisper_cli(root: &Path) -> Option<std::path::PathBuf> {
    let candidates = [
        "whisper-cli.exe",
        "Release/whisper-cli.exe",
        "bin/whisper-cli.exe",
        "whisper-cli",
        "Release/whisper-cli",
        "bin/whisper-cli",
        "whisper-bin-ubuntu-x64/whisper-cli",
        "whisper-bin-ubuntu-arm64/whisper-cli",
        "deepagent-whisper-cli-macos-x64/whisper-cli",
        "deepagent-whisper-cli-macos-arm64/whisper-cli",
        "main.exe",
        "Release/main.exe",
        "main",
    ];
    candidates
        .iter()
        .map(|rel| root.join(rel))
        .find(|p| p.is_file())
}

fn find_sherpa_cli(root: &Path) -> Option<std::path::PathBuf> {
    ["sherpa-onnx-offline.exe", "sherpa-onnx-offline"]
        .iter()
        .map(|name| root.join(name))
        .find(|p| p.is_file())
        .or_else(|| {
            walk_files(root)
                .into_iter()
                .find(|p| p.file_stem().and_then(|s| s.to_str()) == Some("sherpa-onnx-offline"))
        })
}

fn find_sherpa_speaker_cli(root: &Path) -> Option<std::path::PathBuf> {
    walk_files(root).into_iter().find(|path| {
        path.file_stem().and_then(|name| name.to_str())
            == Some("sherpa-onnx-offline-speaker-diarization")
    })
}

fn find_named_file(root: &Path, name: &str) -> Option<std::path::PathBuf> {
    walk_files(root)
        .into_iter()
        .find(|path| path.file_name().and_then(|file_name| file_name.to_str()) == Some(name))
}

fn find_model_file(root: &Path) -> Option<std::path::PathBuf> {
    walk_files(root)
        .into_iter()
        .find(|p| p.file_name().and_then(|s| s.to_str()) == Some("model.int8.onnx"))
}

fn walk_files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            out.extend(walk_files(&p));
        } else {
            out.push(p);
        }
    }
    out
}

fn parse_sherpa_output(output: &str) -> Result<Vec<TranscriptSegmentDto>> {
    let mut segments = Vec::new();
    for line in output.lines() {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim()) {
            let sensevoice_segments = parse_sensevoice_json(&value);
            if !sensevoice_segments.is_empty() {
                segments.extend(sensevoice_segments);
                continue;
            }
        }
        let Some((range, text)) = line.split_once(':') else {
            continue;
        };
        let Some((start, end)) = range.split_once("--") else {
            continue;
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let start_ms = parse_seconds_ms(start.trim()).unwrap_or(0);
        let end_ms = parse_seconds_ms(end.trim()).unwrap_or(start_ms);
        segments.push(TranscriptSegmentDto {
            start_ms,
            end_ms,
            text: text.to_string(),
            speaker: None,
            confidence: None,
        });
    }
    if segments.is_empty() {
        return Err(CoreError::Other(
            "sherpa-onnx returned no transcript segments".to_string(),
        ));
    }
    Ok(segments)
}

fn parse_sensevoice_json(value: &serde_json::Value) -> Vec<TranscriptSegmentDto> {
    let fallback_text = value
        .get("text")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .trim();
    if fallback_text.is_empty() {
        return Vec::new();
    }

    let Some(timestamps) = value.get("timestamps").and_then(|value| value.as_array()) else {
        return vec![sensevoice_fallback_segment(value, fallback_text)];
    };
    let Some(tokens) = value.get("tokens").and_then(|value| value.as_array()) else {
        return vec![sensevoice_fallback_segment(value, fallback_text)];
    };
    if timestamps.len() != tokens.len() || timestamps.is_empty() {
        return vec![sensevoice_fallback_segment(value, fallback_text)];
    }

    let mut segments = Vec::new();
    let mut text = String::new();
    let mut start_ms = 0;
    let mut end_ms = 0;
    let mut previous_seconds = None;
    for (timestamp, token) in timestamps.iter().zip(tokens) {
        let Some(seconds) = timestamp.as_f64() else {
            continue;
        };
        let token = token.as_str().unwrap_or_default();
        if token.is_empty() {
            continue;
        }
        if !text.is_empty() && previous_seconds.is_some_and(|previous| seconds - previous > 0.8) {
            segments.push(TranscriptSegmentDto {
                start_ms,
                end_ms: end_ms.max(start_ms),
                text: std::mem::take(&mut text),
                speaker: None,
                confidence: None,
            });
        }
        if text.is_empty() {
            start_ms = (seconds * 1000.0).round() as u64;
        }
        end_ms = (seconds * 1000.0).round() as u64;
        text.push_str(token);
        previous_seconds = Some(seconds);
    }
    if !text.is_empty() {
        segments.push(TranscriptSegmentDto {
            start_ms,
            end_ms: end_ms.max(start_ms),
            text,
            speaker: None,
            confidence: None,
        });
    }
    if segments.is_empty() {
        vec![sensevoice_fallback_segment(value, fallback_text)]
    } else {
        segments
    }
}

fn sensevoice_fallback_segment(value: &serde_json::Value, text: &str) -> TranscriptSegmentDto {
    let timestamps = value.get("timestamps").and_then(|value| value.as_array());
    let start_ms = timestamps
        .and_then(|values| values.first())
        .and_then(|value| value.as_f64())
        .map(|seconds| (seconds * 1000.0).round() as u64)
        .unwrap_or(0);
    let end_ms = timestamps
        .and_then(|values| values.last())
        .and_then(|value| value.as_f64())
        .map(|seconds| (seconds * 1000.0).round() as u64)
        .unwrap_or(start_ms);
    TranscriptSegmentDto {
        start_ms,
        end_ms: end_ms.max(start_ms),
        text: text.to_string(),
        speaker: None,
        confidence: None,
    }
}

fn parse_diarization_output(output: &str) -> Result<Vec<DiarizationSegment>> {
    let mut segments = Vec::new();
    for line in output.lines() {
        let tokens: Vec<_> = line.split_whitespace().collect();
        if tokens.len() < 4 || tokens[1] != "--" {
            continue;
        }
        let Some(start_ms) = parse_seconds_ms(tokens[0]) else {
            continue;
        };
        let Some(end_ms) = parse_seconds_ms(tokens[2]) else {
            continue;
        };
        let speaker = tokens[3]
            .strip_prefix("speaker_")
            .or_else(|| tokens[3].strip_prefix("Speaker_"))
            .and_then(|value| value.parse::<u32>().ok());
        let Some(speaker) = speaker else {
            continue;
        };
        if end_ms > start_ms {
            segments.push(DiarizationSegment {
                start_ms,
                end_ms,
                speaker,
            });
        }
    }
    if segments.is_empty() {
        return Err(CoreError::Other(
            "speaker diarization returned no segments".to_string(),
        ));
    }
    Ok(segments)
}

fn parse_seconds_ms(s: &str) -> Option<u64> {
    Some((s.parse::<f64>().ok()? * 1000.0).round() as u64)
}

fn parse_transcript_document(raw: &str) -> Result<TranscriptDocumentDto> {
    if let Ok(doc) = serde_json::from_str::<TranscriptDocumentDto>(raw) {
        return Ok(doc);
    }
    let segments = serde_json::from_str::<Vec<TranscriptSegmentDto>>(raw)
        .map_err(|e| CoreError::Other(format!("parse transcript: {e}")))?;
    Ok(TranscriptDocumentDto {
        version: "transcript.v1".to_string(),
        language: "zh".to_string(),
        duration_ms: segments.last().map(|s| s.end_ms).unwrap_or(0),
        segments,
    })
}

fn format_timestamp(ms: u64) -> String {
    format!("{:02}:{:02}", (ms / 60_000) % 60, (ms / 1000) % 60)
}
fn format_srt_timestamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        ms % 1000
    )
}
fn format_vtt_timestamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        ms % 1000
    )
}

fn parse_whisper_json(json: &str) -> Result<Vec<TranscriptSegmentDto>> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| CoreError::Other(format!("parse whisper json: {e}")))?;
    let transcription = value
        .get("transcription")
        .and_then(|v| v.as_array())
        .ok_or_else(|| CoreError::Other("whisper json missing transcription array".to_string()))?;
    let mut out = Vec::with_capacity(transcription.len());
    for item in transcription {
        let text = item
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_string();
        if text.is_empty() {
            continue;
        }
        let offsets = item.get("offsets");
        let timestamps = item.get("timestamps");
        let start_ms = offsets
            .and_then(|o| o.get("from"))
            .and_then(json_number_to_u64)
            .or_else(|| {
                timestamps
                    .and_then(|t| t.get("from"))
                    .and_then(|v| v.as_str())
                    .and_then(parse_whisper_timestamp_ms)
            })
            .unwrap_or(0);
        let end_ms = offsets
            .and_then(|o| o.get("to"))
            .and_then(json_number_to_u64)
            .or_else(|| {
                timestamps
                    .and_then(|t| t.get("to"))
                    .and_then(|v| v.as_str())
                    .and_then(parse_whisper_timestamp_ms)
            })
            .unwrap_or(start_ms);
        out.push(TranscriptSegmentDto {
            start_ms,
            end_ms,
            text,
            speaker: None,
            confidence: None,
        });
    }
    Ok(out)
}

fn json_number_to_u64(v: &serde_json::Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_i64().and_then(|n| u64::try_from(n).ok()))
}

fn parse_whisper_timestamp_ms(s: &str) -> Option<u64> {
    let clean = s.trim().replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let hours: u64 = parts[0].parse().ok()?;
    let minutes: u64 = parts[1].parse().ok()?;
    let seconds: f64 = parts[2].parse().ok()?;
    Some((((hours * 60 + minutes) * 60) as f64 * 1000.0 + seconds * 1000.0).round() as u64)
}

/// Build the default speech engine over the managed whisper-cli sidecar.
pub fn default_engine() -> Arc<dyn TranscriptionEngine> {
    Arc::new(SherpaOnnxEngine::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_path_is_sibling_with_suffix() {
        let p = transcript_path_for("/tmp/recordings/123_meeting.wav");
        assert!(p.to_string_lossy().ends_with("_转写.json"));
        assert!(p.to_string_lossy().contains("123_meeting"));
    }

    #[test]
    fn unavailable_engine_errors() {
        let e = UnavailableEngine;
        let err = e
            .transcribe(Path::new("a.wav"), Path::new("m.bin"), None)
            .unwrap_err();
        assert!(err.to_string().contains("not enabled"));
    }

    #[test]
    fn parses_whisper_json_segments() {
        let json = r#"{
            "transcription": [
                {
                    "timestamps": { "from": "00:00:00,000", "to": "00:00:01,230" },
                    "offsets": { "from": 0, "to": 1230 },
                    "text": " hello "
                }
            ]
        }"#;
        let segments = parse_whisper_json(json).unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].start_ms, 0);
        assert_eq!(segments[0].end_ms, 1230);
        assert_eq!(segments[0].text, "hello");
    }

    // Run this very test executable as a local CLI with a synthetic WAV.
    #[cfg(feature = "audio")]
    #[tokio::test]
    async fn draft_recognizer_reads_a_seekable_preview_and_leaves_no_files() {
        let buffer = LiveBuffer {
            samples: vec![42; 32768],
            sample_rate: 16000,
            last_flush: std::time::Instant::now(),
        };
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let mut preview = None;
            let result = transcribe_live_buffer(
                |path| {
                    preview = Some(path.to_owned());
                    let mut cmd = Command::new(std::env::current_exe().unwrap());
                    cmd.args([
                        "--exact",
                        "speech_service::tests::private_speech_reader",
                        "--ignored",
                        "--nocapture",
                    ])
                    .env("DAS_TEST_WAV", path);
                    runtime.block_on(run_draft_recognizer(cmd, &CancellationToken::new()))
                },
                &buffer,
            )
            .unwrap();
            assert_eq!(result[0].text, "synthetic");
            assert!(!preview.unwrap().exists());
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn draft_recognizer_skips_cancelled_requests() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let result = run_draft_recognizer(Command::new("must-not-start"), &cancel).await;
        assert!(result.unwrap_err().to_string().contains("cancelled"));
    }

    #[cfg(feature = "audio")]
    #[test]
    #[ignore = "child of the private transport test"]
    fn private_speech_reader() {
        use std::io::Read;
        let mut input = std::fs::File::open(std::env::var_os("DAS_TEST_WAV").unwrap()).unwrap();
        let mut bytes = vec![0; 44 + 65536];
        input.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[44..48], &[42, 0, 42, 0]);
        println!("\n0.000 -- 1.000: synthetic");
    }

    #[cfg(feature = "audio")]
    #[tokio::test]
    async fn skydive_private_speech_pipe_roundtrip_and_cancel() {
        use tokio_util::sync::CancellationToken;
        let mut wav = Vec::new();
        write_pcm(&mut wav, &vec![42; 32768], 16000).unwrap();
        let text = run_private_speech(wav, CancellationToken::new(), |path| {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args([
                "--exact",
                "speech_service::tests::private_speech_reader",
                "--ignored",
                "--nocapture",
            ])
            .env("DAS_TEST_WAV", path);
            Ok(cmd)
        })
        .await
        .unwrap();
        assert_eq!(text, "synthetic");
        let cancel = CancellationToken::new();
        let trigger = cancel.clone();
        let result = run_private_speech(vec![0; 65536], cancel, |_| {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args([
                "--exact",
                "speech_service::tests::private_speech_reader",
                "--ignored",
            ]);
            trigger.cancel();
            Ok(cmd)
        })
        .await;
        assert!(result.unwrap_err().to_string().contains("cancelled"));
    }

    #[test]
    fn parses_sherpa_timestamp_lines() {
        let segments =
            parse_sherpa_output("0.000 -- 1.250: hello\n1.250 -- 2.500: world\n").unwrap();
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].end_ms, 1250);
        assert_eq!(segments[1].start_ms, 1250);
    }

    #[test]
    fn parses_sensevoice_json_output() {
        let segments =
            parse_sherpa_output(r#"{"text":"你好世界","timestamps":[0.12,0.34,0.56]}"#).unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].start_ms, 120);
        assert_eq!(segments[0].end_ms, 560);
        assert_eq!(segments[0].text, "你好世界");
    }

    #[test]
    fn splits_sensevoice_json_on_long_pauses() {
        let segments = parse_sherpa_output(
            r#"{"text":"你好世界再见","timestamps":[0.1,0.2,2.0,2.1],"tokens":["你","好","世","界"]}"#,
        )
        .unwrap();
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].text, "你好");
        assert_eq!(segments[1].text, "世界");
        assert_eq!(segments[1].start_ms, 2000);
    }

    #[test]
    fn parses_speaker_diarization_lines() {
        let segments =
            parse_diarization_output("0.000 -- 1.250 speaker_00\n1.250 -- 2.500 speaker_01\n")
                .unwrap();
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].end_ms, 1250);
        assert_eq!(segments[1].speaker, 1);
    }

    #[test]
    fn accepts_legacy_array_transcripts() {
        let doc = parse_transcript_document(
            r#"[{"start_ms":0,"end_ms":100,"text":"hi","speaker":null,"confidence":null}]"#,
        )
        .unwrap();
        assert_eq!(doc.version, "transcript.v1");
        assert_eq!(doc.segments[0].text, "hi");
    }

    #[test]
    fn resamples_live_audio_to_sensevoice_rate() {
        let samples = resample_to_16k(&[0, 1000, 2000, 3000], 32_000);
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0], 0);
    }
}
