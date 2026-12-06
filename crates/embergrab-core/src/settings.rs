//! User settings model. Persistence lives in the engine (a JSON file in the
//! local app-data folder); this module only defines the data and its rules.

use crate::media::{AudioFormat, Container};
use crate::planner::{AudioQuality, OutputKind, Selection, SubtitleChoice, SubtitleFormat, VideoQuality};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MAX_CONCURRENT_LIMIT: u32 = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folder for video downloads.
    pub video_dir: PathBuf,
    /// Folder for audio downloads.
    pub audio_dir: PathBuf,
    /// Folder under which each playlist gets its own sub-folder.
    pub playlist_dir: PathBuf,
    /// Maximum downloads running at once (1–8).
    pub max_concurrent: u32,
    /// Global speed limit in bytes/second; `None` = unlimited.
    pub speed_limit: Option<u64>,
    /// Start downloading right after analysis with the default preset.
    pub auto_download: bool,
    /// Automatically retry failed downloads with transient errors.
    pub auto_retry: bool,
    pub max_retries: u32,
    /// Default choices pre-selected on the analysis screen.
    pub default_kind: OutputKind,
    pub default_video_quality: VideoQuality,
    pub default_container: Container,
    pub default_audio_format: AudioFormat,
    pub default_audio_kbps: u32,
    pub default_subtitle_langs: Vec<String>,
    pub default_subtitle_format: SubtitleFormat,
    pub embed_subtitles: bool,
    pub embed_metadata: bool,
    pub embed_thumbnail: bool,
    /// Prefix playlist items with their position ("01 - Title").
    pub number_playlist_items: bool,
    /// Allow downloading from local / private network addresses.
    pub allow_local_network: bool,
    /// Check GitHub for engine component updates at startup (optional network use).
    pub check_component_updates: bool,
    /// Resume interrupted downloads automatically at startup.
    pub resume_on_startup: bool,
    /// Warn when a URL was already downloaded.
    pub warn_duplicates: bool,
    /// Pick up links copied to the clipboard while EmberGrab is in focus.
    pub watch_clipboard: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            video_dir: PathBuf::new(),
            audio_dir: PathBuf::new(),
            playlist_dir: PathBuf::new(),
            max_concurrent: 3,
            speed_limit: None,
            auto_download: false,
            auto_retry: true,
            max_retries: 3,
            default_kind: OutputKind::Video,
            default_video_quality: VideoQuality::Best,
            default_container: Container::Mp4,
            default_audio_format: AudioFormat::Mp3,
            default_audio_kbps: 192,
            default_subtitle_langs: Vec::new(),
            default_subtitle_format: SubtitleFormat::Srt,
            embed_subtitles: false,
            embed_metadata: true,
            embed_thumbnail: true,
            number_playlist_items: true,
            allow_local_network: false,
            check_component_updates: false,
            resume_on_startup: false,
            warn_duplicates: true,
            watch_clipboard: true,
        }
    }
}

impl Settings {
    /// Clamps values into valid ranges (after loading a possibly hand-edited file).
    pub fn normalize(&mut self) {
        self.max_concurrent = self.max_concurrent.clamp(1, MAX_CONCURRENT_LIMIT);
        self.max_retries = self.max_retries.min(10);
        self.default_audio_kbps = self.default_audio_kbps.clamp(32, 512);
        if self.speed_limit == Some(0) {
            self.speed_limit = None;
        }
        if let Some(l) = self.speed_limit {
            self.speed_limit = Some(l.max(16 * 1024));
        }
        if let VideoQuality::P(p) = self.default_video_quality
            && (p == 0 || p > 8640)
        {
            self.default_video_quality = VideoQuality::Best;
        }
        self.default_subtitle_langs.retain(|l| {
            !l.is_empty()
                && l.len() <= 35
                && l.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        });
    }

    /// The default selection presented for a newly analysed item.
    pub fn default_selection(&self) -> Selection {
        Selection {
            kind: self.default_kind,
            video_quality: self.default_video_quality,
            container: self.default_container,
            audio_format: self.default_audio_format,
            audio_quality: AudioQuality::Kbps(self.default_audio_kbps),
            audio_language: None,
            subtitles: SubtitleChoice {
                langs: self.default_subtitle_langs.clone(),
                format: self.default_subtitle_format,
                embed: self.embed_subtitles,
                keep_files: true,
            },
            embed_metadata: self.embed_metadata,
            embed_thumbnail: self.embed_thumbnail,
        }
    }

    /// Destination folder for a finished item.
    pub fn output_dir(&self, kind: OutputKind, playlist: Option<&str>) -> PathBuf {
        match playlist {
            Some(name) => self
                .playlist_dir
                .join(crate::filename::sanitize_stem(name, "Playlist")),
            None if kind == OutputKind::Audio => self.audio_dir.clone(),
            None => self.video_dir.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_out_of_range_values() {
        let mut s = Settings {
            max_concurrent: 99,
            speed_limit: Some(10),
            default_audio_kbps: 5000,
            ..Settings::default()
        };
        s.default_subtitle_langs = vec!["en".into(), ".*".into(), "".into()];
        s.normalize();
        assert_eq!(s.max_concurrent, MAX_CONCURRENT_LIMIT);
        assert_eq!(s.speed_limit, Some(16 * 1024));
        assert_eq!(s.default_audio_kbps, 512);
        assert_eq!(s.default_subtitle_langs, vec!["en".to_string()]);
    }

    #[test]
    fn tolerates_missing_and_unknown_fields() {
        let s: Settings =
            serde_json::from_str(r#"{"max_concurrent": 2, "future_field": true}"#).expect("parse");
        assert_eq!(s.max_concurrent, 2);
        assert!(s.embed_metadata);
    }

    #[test]
    fn playlist_folder_is_sanitised() {
        let s = Settings {
            playlist_dir: PathBuf::from("C:/dl/Playlists"),
            ..Settings::default()
        };
        assert_eq!(
            s.output_dir(OutputKind::Video, Some("../../evil")),
            PathBuf::from("C:/dl/Playlists").join("-..-evil")
        );
    }

    #[test]
    fn roundtrip() {
        let s = Settings::default();
        let json = serde_json::to_string(&s).expect("ser");
        let back: Settings = serde_json::from_str(&json).expect("de");
        assert_eq!(s, back);
    }
}
