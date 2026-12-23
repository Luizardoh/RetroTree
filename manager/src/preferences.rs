use crate::contracts::{Channel, Result, Retention};
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub channel: Channel,
    pub online: bool,
    #[serde(default)]
    pub retention: Retention,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            channel: Channel::Alpha,
            online: false,
            retention: Retention::default(),
        }
    }
}
pub fn load(dir: &Path) -> Result<Preferences> {
    let path = dir.join("preferences.json");
    match std::fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && !m.file_type().is_symlink() && m.len() <= 4096 => {}
        Ok(_) => return Err("Preferencias no válidas".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Preferences::default()),
        Err(e) => return Err(e.to_string()),
    }
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    if data.len() > 4096 {
        return Err("Preferencias demasiado grandes".into());
    }
    serde_json::from_slice(&data).map_err(|e| e.to_string())
}
pub fn save(dir: &Path, p: &Preferences) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(p).map_err(|e| e.to_string())?;
    let temp = dir.join(format!(".preferences-{}.tmp", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        f.write_all(&bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())?;
        drop(f);
        std::fs::rename(&temp, dir.join("preferences.json")).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_preferences_use_default_retention() {
        let p: Preferences = serde_json::from_str(r#"{"channel":"Alpha","online":false}"#).unwrap();
        assert_eq!(p.retention, Retention::TwoNewest);
    }
}
