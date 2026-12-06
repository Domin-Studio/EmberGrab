//! Settings persistence: a JSON file in the user's config folder, written
//! atomically (temp file + rename) so a crash can't leave it half-written.

use embergrab_core::settings::Settings;
use std::path::Path;

pub fn load(path: &Path) -> Settings {
    let mut s = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<Settings>(&bytes).unwrap_or_else(|e| {
            tracing::warn!("settings file is invalid ({e}); using defaults");
            let _ = std::fs::rename(path, path.with_extension("json.invalid"));
            Settings::default()
        }),
        Err(_) => Settings::default(),
    };
    s.normalize();
    s
}

pub fn save(path: &Path, s: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(s).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load() {
        let d = tempfile::tempdir().expect("tmp");
        let p = d.path().join("cfg").join("settings.json");
        let s = Settings {
            max_concurrent: 5,
            speed_limit: Some(1_000_000),
            ..Settings::default()
        };
        save(&p, &s).expect("save");
        assert_eq!(load(&p), s);
    }

    #[test]
    fn corrupt_file_falls_back_and_is_kept_aside() {
        let d = tempfile::tempdir().expect("tmp");
        let p = d.path().join("settings.json");
        std::fs::write(&p, b"{not json").expect("w");
        assert_eq!(load(&p), Settings::default());
        assert!(d.path().join("settings.json.invalid").exists());
    }
}
