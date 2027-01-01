//! A single replaceable projection per session. Only the session log owns
//! history. Missing, stale or corrupt projections force authoritative replay.
use super::session_files;
use deepagent_core::error::{CoreError, Result};
use deepagent_core::event::{CompactionCheckpoint, Event, EventPayload};
use sha2::{Digest, Sha256};
use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::path::Path;

const INLINE_BYTES: usize = 256 * 1024;
const CACHE: &str = "model-resume.json.zst";

fn digest(file: &mut std::fs::File) -> std::io::Result<String> {
    file.rewind()?;
    let mut hash = Sha256::new();
    std::io::copy(file, &mut hash)?;
    file.rewind()?;
    Ok(format!("sha256:{:x}", hash.finalize()))
}

pub(super) fn publish(root: &Path, checkpoint: &mut CompactionCheckpoint) -> Result<()> {
    let Some(meta) = checkpoint
        .resume_metadata
        .as_ref()
        .filter(|v| v["schema"] == 3)
    else {
        return Ok(());
    };
    let len = crate::bounded_read::json_len(meta, usize::MAX)?;
    if len <= INLINE_BYTES {
        return Ok(());
    }
    let dir = session_files::session_dir(root, checkpoint.session_id);
    let save = || -> std::io::Result<String> {
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        let mut encoder = zstd::stream::write::Encoder::new(tmp.as_file_mut(), 3)?;
        encoder.include_checksum(true)?;
        {
            let mut writer = BufWriter::new(&mut encoder);
            serde_json::to_writer(&mut writer, meta)?;
            writer.flush()?;
        }
        let file = encoder.finish()?;
        file.sync_all()?;
        let hash = digest(file)?;
        tmp.persist(dir.join(CACHE)).map_err(|e| e.error)?;
        Ok(hash)
    };
    let hash = save()
        .map_err(|e| CoreError::Persistence(format!("write session resume projection: {e}")))?;
    checkpoint.resume_metadata = Some(serde_json::json!({
        "schema":4, "source":"deepagent", "strategy":meta["strategy"],
        "bytes":len, "sha256":hash,
    }));
    Ok(())
}

pub(super) fn restore(root: &Path, event: &mut Event) {
    let EventPayload::CompactionCheckpoint { checkpoint } = &mut event.payload else {
        return;
    };
    let Some(reference) = checkpoint
        .resume_metadata
        .as_ref()
        .filter(|v| v["schema"] == 4)
    else {
        return;
    };
    if checkpoint.session_id != event.session_id || checkpoint.source_event_count != event.sequence
    {
        return;
    }
    let load = || -> Option<serde_json::Value> {
        let bytes = reference["bytes"].as_u64()?;
        let path = session_files::session_dir(root, event.session_id).join(CACHE);
        if !path.symlink_metadata().ok()?.is_file() {
            return None;
        }
        let mut file = std::fs::File::open(path).ok()?;
        if digest(&mut file).ok()? != reference["sha256"].as_str()? {
            return None;
        }
        let decoder = zstd::stream::read::Decoder::new(file).ok()?;
        let mut limited = decoder.take(bytes.checked_add(1)?);
        let value: serde_json::Value =
            serde_json::from_reader(BufReader::new(&mut limited)).ok()?;
        (limited.limit() == 1 && value["schema"] == 3).then_some(value)
    };
    if let Some(meta) = load() {
        checkpoint.resume_metadata = Some(meta);
    } else {
        tracing::warn!(session_id=%event.session_id, "resume projection unavailable, using full replay");
    }
}
