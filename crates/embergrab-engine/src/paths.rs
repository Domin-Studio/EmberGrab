//! Application directories. Everything EmberGrab stores lives under the user's
//! local profile; nothing is written next to the executable.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    /// Settings (roaming config dir).
    pub config_dir: PathBuf,
    /// Database, managed tools, caches, logs (local data dir).
    pub data_dir: PathBuf,
    pub tools_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub thumb_cache_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub db_path: PathBuf,
    pub settings_path: PathBuf,
    /// The user's Downloads folder (default parent for media folders).
    pub downloads_dir: PathBuf,
}

impl AppPaths {
    /// Resolves the standard per-user directories.
    ///
    /// Portable mode: if `EMBERGRAB_HOME` is set, or a file named `portable`
    /// (or `portable.txt`) sits next to `embergrab.exe`, everything (settings,
    /// data, components and downloads) lives in that folder instead.
    pub fn standard() -> std::io::Result<Self> {
        if let Some(home) = portable_home() {
            return Ok(Self::portable(&home));
        }
        let proj = directories::ProjectDirs::from("com", "Domin-Studio", "EmberGrab")
            .ok_or_else(|| std::io::Error::other("could not determine the user profile directory"))?;
        let downloads = directories::UserDirs::new()
            .and_then(|u| u.download_dir().map(Path::to_path_buf))
            .unwrap_or_else(|| proj.data_local_dir().join("Downloads"));
        Ok(Self::with_roots(
            proj.config_dir(),
            proj.data_local_dir(),
            &downloads,
        ))
    }

    /// Everything under one folder: `config/`, `data/` and `Downloads/`.
    pub fn portable(home: &Path) -> Self {
        Self::with_roots(&home.join("config"), &home.join("data"), &home.join("Downloads"))
    }

    /// Paths under explicit roots (used by tests and portable setups).
    pub fn with_roots(config_dir: &Path, data_dir: &Path, downloads_dir: &Path) -> Self {
        Self {
            config_dir: config_dir.to_path_buf(),
            data_dir: data_dir.to_path_buf(),
            tools_dir: data_dir.join("tools"),
            cache_dir: data_dir.join("cache"),
            thumb_cache_dir: data_dir.join("cache").join("thumbnails"),
            logs_dir: data_dir.join("logs"),
            db_path: data_dir.join("embergrab.sqlite3"),
            settings_path: config_dir.join("settings.json"),
            downloads_dir: downloads_dir.to_path_buf(),
        }
    }

    pub fn create_all(&self) -> std::io::Result<()> {
        for d in [
            &self.config_dir,
            &self.data_dir,
            &self.tools_dir,
            &self.cache_dir,
            &self.thumb_cache_dir,
            &self.logs_dir,
        ] {
            std::fs::create_dir_all(d)?;
        }
        Ok(())
    }

    /// Default media folders: `Downloads\EmberGrab\{Videos,Audio,Playlists}`.
    pub fn default_media_dirs(&self) -> (PathBuf, PathBuf, PathBuf) {
        let root = self.downloads_dir.join("EmberGrab");
        (root.join("Videos"), root.join("Audio"), root.join("Playlists"))
    }
}

/// Name of the hidden per-folder directory holding in-progress downloads.
pub const TEMP_DIR_NAME: &str = ".embergrab-tmp";

/// Temporary working directory for a job: on the same volume as its destination
/// so finishing is an instant rename, never a copy.
pub fn job_temp_dir(output_dir: &Path, job_id: i64) -> PathBuf {
    output_dir.join(TEMP_DIR_NAME).join(job_id.to_string())
}

/// Marks a directory hidden in Explorer (best effort, Windows only).
pub fn hide_dir(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
        };
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 string that outlives both calls.
        unsafe {
            let attrs = GetFileAttributesW(wide.as_ptr());
            if attrs != INVALID_FILE_ATTRIBUTES {
                SetFileAttributesW(wide.as_ptr(), attrs | FILE_ATTRIBUTE_HIDDEN);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// The portable folder, if portable mode is on (see [`AppPaths::standard`]).
pub fn portable_home() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("EMBERGRAB_HOME").filter(|h| !h.is_empty()) {
        return Some(PathBuf::from(home));
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    has_portable_marker(dir).then(|| dir.to_path_buf())
}

/// True if `dir` contains a `portable` or `portable.txt` marker file.
pub fn has_portable_marker(dir: &Path) -> bool {
    ["portable", "portable.txt"].iter().any(|m| dir.join(m).is_file())
}

#[cfg(test)]
mod portable_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn portable_layout_and_marker() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!has_portable_marker(dir.path()));
        std::fs::write(dir.path().join("portable.txt"), "").unwrap();
        assert!(has_portable_marker(dir.path()));
        let p = AppPaths::portable(dir.path());
        assert_eq!(p.settings_path, dir.path().join("config").join("settings.json"));
        assert_eq!(p.tools_dir, dir.path().join("data").join("tools"));
        assert_eq!(p.downloads_dir, dir.path().join("Downloads"));
    }
}
