//! Media model shared by the engine and UI, plus codec/container compatibility.

use serde::{Deserialize, Serialize};

/// Which engine handles a URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Backend {
    /// yt-dlp site extraction.
    YtDlp,
    /// EmberGrab's native Rust HTTP downloader (direct media files).
    Native,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaFormat {
    pub id: String,
    pub ext: String,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f32>,
    /// Total / video / audio bitrate in kbit/s.
    pub tbr: Option<f32>,
    pub vbr: Option<f32>,
    pub abr: Option<f32>,
    pub asr: Option<u32>,
    pub audio_channels: Option<u32>,
    pub filesize: Option<u64>,
    /// True when `filesize` is only an estimate.
    pub filesize_approx: bool,
    pub protocol: Option<String>,
    pub language: Option<String>,
    /// yt-dlp's language preference; the original audio track has the highest value.
    pub language_preference: Option<i32>,
    pub note: Option<String>,
    pub dynamic_range: Option<String>,
    pub drm: bool,
}

impl MediaFormat {
    pub fn has_video(&self) -> bool {
        self.vcodec.is_some()
    }
    pub fn has_audio(&self) -> bool {
        self.acodec.is_some()
    }
    pub fn video_codec(&self) -> Option<VideoCodec> {
        self.vcodec.as_deref().map(VideoCodec::from_name)
    }
    pub fn audio_codec(&self) -> Option<AudioCodec> {
        self.acodec.as_deref().map(AudioCodec::from_name)
    }
    /// The "p" number users know: the short side of the frame, so a 1080×1920
    /// vertical video is "1080p" rather than "1920p".
    pub fn quality_p(&self) -> Option<u32> {
        match (self.width, self.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some(w.min(h)),
            (_, Some(h)) if h > 0 => Some(h),
            _ => None,
        }
    }
    pub fn is_hdr(&self) -> bool {
        self.dynamic_range
            .as_deref()
            .is_some_and(|d| !d.eq_ignore_ascii_case("SDR"))
    }
    /// Size in bytes, measured or estimated from bitrate × duration.
    pub fn size_estimate(&self, duration: Option<f64>) -> Option<u64> {
        if let Some(s) = self.filesize {
            return Some(s);
        }
        let kbps = self.tbr.or(match (self.vbr, self.abr) {
            (Some(v), Some(a)) => Some(v + a),
            (v, a) => v.or(a),
        })?;
        let d = duration?;
        if kbps <= 0.0 || d <= 0.0 {
            return None;
        }
        Some((kbps as f64 * 1000.0 / 8.0 * d) as u64)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleTrack {
    /// Language code as reported by the source (e.g. `en`, `en-US`, `pt-BR`).
    pub lang: String,
    pub name: Option<String>,
    /// Automatically generated captions (e.g. YouTube ASR).
    pub auto: bool,
    /// Available file formats (`vtt`, `srv3`, `ttml`, …).
    pub formats: Vec<String>,
}

impl SubtitleTrack {
    pub fn is_forced(&self) -> bool {
        self.name
            .as_deref()
            .is_some_and(|n| n.to_ascii_lowercase().contains("forced"))
    }
    pub fn label(&self) -> String {
        let base = self.name.clone().unwrap_or_else(|| self.lang.clone());
        let mut s = if base == self.lang {
            base
        } else {
            format!("{base} ({})", self.lang)
        };
        if self.auto {
            s.push_str(" — auto-generated");
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub id: String,
    pub title: String,
    /// The canonical page URL to hand back to the backend for download.
    pub webpage_url: String,
    /// Backend extractor name (e.g. yt-dlp's `extractor_key`), or "Direct".
    pub extractor: String,
    pub backend: Backend,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub upload_date: Option<String>,
    pub is_live: bool,
    pub was_live: bool,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<String>,
    pub formats: Vec<MediaFormat>,
    pub subtitles: Vec<SubtitleTrack>,
}

impl MediaInfo {
    /// Formats that can actually be downloaded (no DRM, not storyboard images).
    pub fn usable_formats(&self) -> impl Iterator<Item = &MediaFormat> {
        self.formats
            .iter()
            .filter(|f| !f.drm && (f.has_video() || f.has_audio()))
    }
    pub fn has_drm_only(&self) -> bool {
        !self.formats.is_empty()
            && self
                .formats
                .iter()
                .filter(|f| f.has_video() || f.has_audio())
                .all(|f| f.drm)
    }
    /// Distinct video qualities ("p" values), highest first.
    pub fn available_qualities(&self) -> Vec<u32> {
        let mut q: Vec<u32> = self
            .usable_formats()
            .filter(|f| f.has_video())
            .filter_map(|f| f.quality_p())
            .collect();
        q.sort_unstable_by(|a, b| b.cmp(a));
        q.dedup();
        q
    }
    pub fn has_video(&self) -> bool {
        self.usable_formats().any(|f| f.has_video())
    }
    pub fn has_audio(&self) -> bool {
        self.usable_formats().any(|f| f.has_audio())
    }
    /// Distinct audio-track languages (for multi-language audio sources).
    pub fn audio_languages(&self) -> Vec<String> {
        let mut langs: Vec<String> = Vec::new();
        for f in self.usable_formats().filter(|f| f.has_audio() && !f.has_video()) {
            if let Some(l) = &f.language
                && !langs.contains(l)
            {
                langs.push(l.clone());
            }
        }
        langs
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaylistEntry {
    pub index: usize,
    pub id: Option<String>,
    pub url: String,
    pub title: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub uploader: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaylistInfo {
    pub id: String,
    pub title: String,
    pub webpage_url: String,
    pub extractor: String,
    pub uploader: Option<String>,
    pub entries: Vec<PlaylistEntry>,
}

/// Result of analysing a URL.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Analysis {
    Media(Box<MediaInfo>),
    Playlist(PlaylistInfo),
}

// ---------------------------------------------------------------------------
// Codecs and containers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VideoCodec {
    H264,
    Hevc,
    Vp8,
    Vp9,
    Av1,
    Mpeg4,
    Other,
}

impl VideoCodec {
    /// Accepts yt-dlp style (`avc1.640028`, `vp09.00.40.08`, `av01.0.08M.08`) and
    /// FFmpeg style (`h264`, `hevc`, `vp9`, `av1`) names.
    pub fn from_name(name: &str) -> Self {
        let n = name.to_ascii_lowercase();
        let n = n.as_str();
        if n.starts_with("avc") || n.starts_with("h264") {
            Self::H264
        } else if n.starts_with("hev")
            || n.starts_with("hvc")
            || n.starts_with("h265")
            || n.starts_with("hevc")
        {
            Self::Hevc
        } else if n.starts_with("vp09") || n.starts_with("vp9") {
            Self::Vp9
        } else if n.starts_with("vp08") || n.starts_with("vp8") {
            Self::Vp8
        } else if n.starts_with("av01") || n.starts_with("av1") {
            Self::Av1
        } else if n.starts_with("mp4v") || n == "mpeg4" {
            Self::Mpeg4
        } else {
            Self::Other
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC",
            Self::Vp8 => "VP8",
            Self::Vp9 => "VP9",
            Self::Av1 => "AV1",
            Self::Mpeg4 => "MPEG-4",
            Self::Other => "Other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioCodec {
    Aac,
    Opus,
    Vorbis,
    Mp3,
    Flac,
    Alac,
    Ac3,
    Eac3,
    Pcm,
    Other,
}

impl AudioCodec {
    pub fn from_name(name: &str) -> Self {
        let n = name.to_ascii_lowercase();
        let n = n.as_str();
        if n.starts_with("mp3") || n == "mp4a.40.34" || n == "mp4a.6b" {
            Self::Mp3
        } else if n.starts_with("mp4a") || n.starts_with("aac") {
            Self::Aac
        } else if n.starts_with("opus") {
            Self::Opus
        } else if n.starts_with("vorbis") {
            Self::Vorbis
        } else if n.starts_with("flac") {
            Self::Flac
        } else if n.starts_with("alac") {
            Self::Alac
        } else if n.starts_with("ec-3") || n.starts_with("eac3") {
            Self::Eac3
        } else if n.starts_with("ac-3") || n.starts_with("ac3") {
            Self::Ac3
        } else if n.starts_with("pcm") {
            Self::Pcm
        } else {
            Self::Other
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Aac => "AAC",
            Self::Opus => "Opus",
            Self::Vorbis => "Vorbis",
            Self::Mp3 => "MP3",
            Self::Flac => "FLAC",
            Self::Alac => "ALAC",
            Self::Ac3 => "AC-3",
            Self::Eac3 => "E-AC-3",
            Self::Pcm => "PCM",
            Self::Other => "Other",
        }
    }
    pub fn is_lossless(self) -> bool {
        matches!(self, Self::Flac | Self::Alac | Self::Pcm)
    }
}

/// Video output containers EmberGrab can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Container {
    Mp4,
    Mkv,
    Webm,
    Mov,
    Avi,
}

impl Container {
    pub const ALL: [Container; 5] = [Self::Mp4, Self::Mkv, Self::Webm, Self::Mov, Self::Avi];

    pub fn ext(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Webm => "webm",
            Self::Mov => "mov",
            Self::Avi => "avi",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mkv => "MKV",
            Self::Webm => "WebM",
            Self::Mov => "MOV",
            Self::Avi => "AVI",
        }
    }
    pub fn from_ext(ext: &str) -> Option<Self> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "mp4" | "m4v" => Self::Mp4,
            "mkv" => Self::Mkv,
            "webm" => Self::Webm,
            "mov" => Self::Mov,
            "avi" => Self::Avi,
            _ => return None,
        })
    }
    /// Can a stream of this video codec be copied into the container without re-encoding?
    pub fn accepts_video(self, codec: VideoCodec) -> bool {
        use VideoCodec::*;
        match self {
            Self::Mkv => true,
            Self::Mp4 => matches!(codec, H264 | Hevc | Av1 | Vp9 | Mpeg4),
            Self::Mov => matches!(codec, H264 | Hevc | Mpeg4),
            Self::Webm => matches!(codec, Vp8 | Vp9 | Av1),
            Self::Avi => matches!(codec, Mpeg4),
        }
    }
    pub fn accepts_audio(self, codec: AudioCodec) -> bool {
        use AudioCodec::*;
        match self {
            Self::Mkv => true,
            Self::Mp4 => matches!(codec, Aac | Mp3 | Opus | Flac | Alac | Ac3 | Eac3),
            Self::Mov => matches!(codec, Aac | Mp3 | Alac | Pcm | Ac3),
            Self::Webm => matches!(codec, Opus | Vorbis),
            Self::Avi => matches!(codec, Mp3 | Ac3 | Pcm),
        }
    }
    /// Subtitle embedding support (and the codec FFmpeg needs).
    pub fn subtitle_codec(self) -> Option<&'static str> {
        match self {
            Self::Mp4 | Self::Mov => Some("mov_text"),
            Self::Mkv => Some("copy"),
            Self::Webm => Some("webvtt"),
            Self::Avi => None,
        }
    }
    /// Preference order when choosing between video codecs for this container
    /// (first = most preferred). Favours playback compatibility for MP4/MOV.
    pub fn video_preference(self) -> &'static [VideoCodec] {
        use VideoCodec::*;
        match self {
            Self::Mp4 => &[H264, Av1, Vp9, Hevc],
            Self::Mov => &[H264, Hevc],
            Self::Webm => &[Vp9, Av1, Vp8],
            Self::Mkv => &[Av1, Vp9, H264, Hevc],
            Self::Avi => &[Mpeg4, H264],
        }
    }
    pub fn audio_preference(self) -> &'static [AudioCodec] {
        use AudioCodec::*;
        match self {
            Self::Mp4 | Self::Mov => &[Aac, Mp3],
            Self::Webm => &[Opus, Vorbis],
            Self::Mkv => &[Opus, Aac, Vorbis],
            Self::Avi => &[Mp3, Aac],
        }
    }
}

/// Audio output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioFormat {
    /// Keep the source audio stream as-is (no conversion).
    Original,
    Mp3,
    M4a,
    Aac,
    Opus,
    Flac,
    Wav,
}

impl AudioFormat {
    pub const ALL: [AudioFormat; 7] = [
        Self::Original,
        Self::Mp3,
        Self::M4a,
        Self::Aac,
        Self::Opus,
        Self::Flac,
        Self::Wav,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Mp3 => "MP3",
            Self::M4a => "M4A",
            Self::Aac => "AAC",
            Self::Opus => "Opus",
            Self::Flac => "FLAC",
            Self::Wav => "WAV",
        }
    }
    /// File extension; `None` for `Original` (decided by the source).
    pub fn ext(self) -> Option<&'static str> {
        match self {
            Self::Original => None,
            Self::Mp3 => Some("mp3"),
            Self::M4a => Some("m4a"),
            Self::Aac => Some("aac"),
            Self::Opus => Some("opus"),
            Self::Flac => Some("flac"),
            Self::Wav => Some("wav"),
        }
    }
    /// The codec this format stores.
    pub fn codec(self) -> Option<AudioCodec> {
        match self {
            Self::Original => None,
            Self::Mp3 => Some(AudioCodec::Mp3),
            Self::M4a | Self::Aac => Some(AudioCodec::Aac),
            Self::Opus => Some(AudioCodec::Opus),
            Self::Flac => Some(AudioCodec::Flac),
            Self::Wav => Some(AudioCodec::Pcm),
        }
    }
    pub fn is_lossless(self) -> bool {
        matches!(self, Self::Flac | Self::Wav)
    }
    /// Whether a bitrate choice makes sense.
    pub fn has_bitrate(self) -> bool {
        matches!(self, Self::Mp3 | Self::M4a | Self::Aac | Self::Opus)
    }
    /// Cover art embedding support.
    pub fn supports_cover(self) -> bool {
        matches!(self, Self::Mp3 | Self::M4a | Self::Flac)
    }
    pub fn from_ext(ext: &str) -> Option<Self> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "mp3" => Self::Mp3,
            "m4a" => Self::M4a,
            "aac" => Self::Aac,
            "opus" => Self::Opus,
            "flac" => Self::Flac,
            "wav" => Self::Wav,
            _ => return None,
        })
    }
}

/// File extensions EmberGrab treats as media it may open with the default app.
pub const MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "flv", "ts", "3gp", "mp3", "m4a", "aac", "opus", "ogg", "oga",
    "flac", "wav", "weba", "srt", "vtt", "ass", "ssa", "lrc",
];

pub fn is_media_extension(ext: &str) -> bool {
    MEDIA_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codec_names() {
        assert_eq!(VideoCodec::from_name("avc1.640028"), VideoCodec::H264);
        assert_eq!(VideoCodec::from_name("vp09.00.40.08"), VideoCodec::Vp9);
        assert_eq!(VideoCodec::from_name("vp9"), VideoCodec::Vp9);
        assert_eq!(VideoCodec::from_name("av01.0.08M.08"), VideoCodec::Av1);
        assert_eq!(VideoCodec::from_name("hvc1.2.4.L153"), VideoCodec::Hevc);
        assert_eq!(VideoCodec::from_name("hevc"), VideoCodec::Hevc);
        assert_eq!(AudioCodec::from_name("mp4a.40.2"), AudioCodec::Aac);
        assert_eq!(AudioCodec::from_name("opus"), AudioCodec::Opus);
        assert_eq!(AudioCodec::from_name("ec-3"), AudioCodec::Eac3);
        assert_eq!(AudioCodec::from_name("pcm_s16le"), AudioCodec::Pcm);
    }

    #[test]
    fn container_rules() {
        assert!(Container::Mp4.accepts_video(VideoCodec::Vp9));
        assert!(!Container::Mov.accepts_video(VideoCodec::Vp9));
        assert!(!Container::Webm.accepts_video(VideoCodec::H264));
        assert!(!Container::Webm.accepts_audio(AudioCodec::Aac));
        assert!(Container::Mkv.accepts_video(VideoCodec::Other));
        assert!(!Container::Avi.accepts_video(VideoCodec::H264));
    }

    #[test]
    fn quality_p_uses_short_side() {
        let mut f = fmt("1", Some("avc1"), None);
        f.width = Some(1080);
        f.height = Some(1920);
        assert_eq!(f.quality_p(), Some(1080));
        f.width = None;
        assert_eq!(f.quality_p(), Some(1920));
    }

    #[test]
    fn size_estimate_from_bitrate() {
        let mut f = fmt("1", Some("avc1"), None);
        f.tbr = Some(1000.0);
        assert_eq!(f.size_estimate(Some(8.0)), Some(1_000_000));
        assert_eq!(f.size_estimate(None), None);
        f.filesize = Some(42);
        assert_eq!(f.size_estimate(None), Some(42));
    }

    pub(crate) fn fmt(id: &str, v: Option<&str>, a: Option<&str>) -> MediaFormat {
        MediaFormat {
            id: id.into(),
            ext: "mp4".into(),
            vcodec: v.map(Into::into),
            acodec: a.map(Into::into),
            width: None,
            height: None,
            fps: None,
            tbr: None,
            vbr: None,
            abr: None,
            asr: None,
            audio_channels: None,
            filesize: None,
            filesize_approx: false,
            protocol: None,
            language: None,
            language_preference: None,
            note: None,
            dynamic_range: None,
            drm: false,
        }
    }
}
