//! Small desktop-only preferences. Atomic writes never replace good data on serialization failure.
use serde::{de::DeserializeOwned, Serialize};
use std::io::Write;
use std::path::Path;

pub fn read<T: DeserializeOwned + Default>(path: &Path) -> Result<T, String> {
    match std::fs::read(path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|e| format!("read desktop preferences: {e}"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(format!("read desktop preferences: {e}")),
    }
}

pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path.parent().ok_or("preferences directory missing")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut file, value).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(path)
        .map_err(|e| format!("save desktop preferences: {e}"))?;
    Ok(())
}

// A window with a browser child is no longer a single WebviewWindow.
// Only the desktop's own view may edit preferences, never its web content.
pub fn require_desktop(caller: &tauri::Webview) -> Result<(), String> {
    let label = caller.label();
    if label == caller.window().label() && (label == "main" || label.starts_with("session-")) {
        Ok(())
    } else {
        Err("desktop settings are only available in application windows".into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn atomic_preferences_roundtrip_and_corruption_is_visible() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        assert_eq!(
            super::read::<Vec<String>>(&path).unwrap(),
            Vec::<String>::new()
        );
        super::write(&path, &vec!["first"]).unwrap();
        super::write(&path, &vec!["second"]).unwrap();
        assert_eq!(super::read::<Vec<String>>(&path).unwrap(), ["second"]);
        std::fs::write(&path, "broken").unwrap();
        assert!(super::read::<Vec<String>>(&path).is_err());
    }
}
