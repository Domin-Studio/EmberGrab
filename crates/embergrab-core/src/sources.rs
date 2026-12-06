//! Built-in source registry.
//!
//! Every supported website is described here, compiled into EmberGrab. This is
//! an internal table, not a plugin system: there is no way to add sources at
//! runtime. Support levels are honest and must match SUPPORTED-SOURCES.md —
//! a source is only `Tested` after it has passed the live compatibility checks
//! documented there.

use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub enum SupportLevel {
    /// Verified end-to-end (analysis, quality selection, download, audio).
    Tested,
    /// Works for common cases; some URL types or features are unverified.
    Partial,
    /// Recognised and routed to the extraction engine, but not yet verified.
    Experimental,
}

impl SupportLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tested => "Tested",
            Self::Partial => "Partial",
            Self::Experimental => "Experimental",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceKind {
    VideoSharing,
    Social,
    Streaming,
    Audio,
    Archive,
    Direct,
    Generic,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SourceDef {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: SourceKind,
    /// Registrable domains; subdomains match too.
    pub domains: &'static [&'static str],
    pub level: SupportLevel,
    pub playlists: bool,
    pub subtitles: bool,
    /// Needs the JavaScript runtime component (Deno) for full support.
    pub needs_js_runtime: bool,
    /// Short, user-facing limitation note.
    pub notes: &'static str,
}

macro_rules! src {
    ($id:literal, $name:literal, $kind:ident, [$($d:literal),+], $lvl:ident, pl=$pl:literal, subs=$subs:literal, js=$js:literal, $notes:literal) => {
        SourceDef {
            id: $id,
            name: $name,
            kind: SourceKind::$kind,
            domains: &[$($d),+],
            level: SupportLevel::$lvl,
            playlists: $pl,
            subtitles: $subs,
            needs_js_runtime: $js,
            notes: $notes,
        }
    };
}

/// The built-in registry. Order matters only for display.
pub static SOURCES: &[SourceDef] = &[
    src!(
        "youtube",
        "YouTube",
        VideoSharing,
        ["youtube.com", "youtu.be", "youtube-nocookie.com"],
        Partial,
        pl = true,
        subs = true,
        js = true,
        "Public videos, Shorts, playlists and public Mixes. Verified: single video, audio to MP3, playlist items. Private playlists, personal \"My Mix\", members-only and age-restricted videos are not supported."
    ),
    src!(
        "vimeo",
        "Vimeo",
        VideoSharing,
        ["vimeo.com"],
        Experimental,
        pl = true,
        subs = true,
        js = false,
        "Vimeo currently requires a logged-in account for most videos (yt-dlp, December 2026), which EmberGrab does not support. Password-protected and paid videos are not supported either."
    ),
    src!(
        "dailymotion",
        "Dailymotion",
        VideoSharing,
        ["dailymotion.com", "dai.ly"],
        Experimental,
        pl = true,
        subs = true,
        js = false,
        "Public videos and playlists."
    ),
    src!(
        "rumble",
        "Rumble",
        VideoSharing,
        ["rumble.com"],
        Experimental,
        pl = false,
        subs = false,
        js = false,
        "Public videos."
    ),
    src!(
        "bilibili",
        "Bilibili",
        VideoSharing,
        ["bilibili.com", "b23.tv", "bilibili.tv"],
        Experimental,
        pl = true,
        subs = true,
        js = false,
        "Public videos. Some high qualities require a logged-in account (not supported)."
    ),
    src!(
        "tiktok",
        "TikTok",
        Social,
        ["tiktok.com"],
        Experimental,
        pl = false,
        subs = true,
        js = false,
        "Public videos. Private and region-restricted posts are not supported."
    ),
    src!(
        "instagram",
        "Instagram",
        Social,
        ["instagram.com", "instagr.am"],
        Experimental,
        pl = false,
        subs = false,
        js = false,
        "Public posts and reels. Many posts require login, which EmberGrab does not support."
    ),
    src!(
        "facebook",
        "Facebook",
        Social,
        ["facebook.com", "fb.watch", "fb.com"],
        Experimental,
        pl = false,
        subs = true,
        js = false,
        "Public videos and reels only."
    ),
    src!(
        "x",
        "X (Twitter)",
        Social,
        ["x.com", "twitter.com"],
        Experimental,
        pl = false,
        subs = false,
        js = false,
        "Public posts with video. Protected accounts are not supported."
    ),
    src!(
        "reddit",
        "Reddit",
        Social,
        ["reddit.com", "redd.it"],
        Experimental,
        pl = false,
        subs = false,
        js = false,
        "Public posts with hosted video (v.redd.it)."
    ),
    src!(
        "pinterest",
        "Pinterest",
        Social,
        [
            "pinterest.com",
            "pin.it",
            "pinterest.co.uk",
            "pinterest.de",
            "pinterest.fr",
            "pinterest.ca"
        ],
        Experimental,
        pl = false,
        subs = false,
        js = false,
        "Public video pins."
    ),
    src!(
        "tumblr",
        "Tumblr",
        Social,
        ["tumblr.com"],
        Experimental,
        pl = false,
        subs = false,
        js = false,
        "Public posts with video."
    ),
    src!(
        "twitch",
        "Twitch",
        Streaming,
        ["twitch.tv"],
        Experimental,
        pl = false,
        subs = false,
        js = false,
        "Clips and past broadcasts (VODs) that are publicly available. Live streams and subscriber-only VODs are not supported."
    ),
    src!(
        "soundcloud",
        "SoundCloud",
        Audio,
        ["soundcloud.com"],
        Experimental,
        pl = true,
        subs = false,
        js = false,
        "Tracks the artist has made available for streaming. Go+ (paid) tracks are not supported."
    ),
    src!(
        "bandcamp",
        "Bandcamp",
        Audio,
        ["bandcamp.com"],
        Experimental,
        pl = true,
        subs = false,
        js = false,
        "Freely streamable tracks (128 kbps MP3 stream). Purchased high-quality files must be downloaded from Bandcamp."
    ),
    src!(
        "archive",
        "Internet Archive",
        Archive,
        ["archive.org"],
        Partial,
        pl = true,
        subs = false,
        js = false,
        "Public items. Verified: single video download. Ideal for public-domain and Creative Commons media."
    ),
    src!(
        "streamable",
        "Streamable",
        VideoSharing,
        ["streamable.com"],
        Experimental,
        pl = false,
        subs = false,
        js = false,
        "Public videos."
    ),
    src!(
        "peertube_framatube",
        "PeerTube (Framatube)",
        VideoSharing,
        ["framatube.org"],
        Experimental,
        pl = true,
        subs = true,
        js = false,
        "Public videos on this instance; other PeerTube instances are handled as Generic."
    ),
];

/// What EmberGrab knows about a URL before analysing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceMatch {
    /// A built-in, recognised site.
    Known(&'static SourceDef),
    /// A direct media file (handled by the native downloader).
    Direct,
    /// A direct HLS/DASH manifest (handled by the extraction engine).
    Manifest,
    /// Unknown site — will be tried with the generic extractor.
    Generic,
}

impl SourceMatch {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Known(d) => d.name,
            Self::Direct => "Direct link",
            Self::Manifest => "Stream manifest",
            Self::Generic => "Other website",
        }
    }
    pub fn id(&self) -> &'static str {
        match self {
            Self::Known(d) => d.id,
            Self::Direct => "direct",
            Self::Manifest => "manifest",
            Self::Generic => "generic",
        }
    }
    pub fn level(&self) -> SupportLevel {
        match self {
            Self::Known(d) => d.level,
            // Covered by automated integration tests against a local server.
            Self::Direct => SupportLevel::Tested,
            Self::Manifest | Self::Generic => SupportLevel::Experimental,
        }
    }
}

const DIRECT_EXTS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wav",
    "3gp",
];
const MANIFEST_EXTS: &[&str] = &["m3u8", "mpd"];

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain
        || (host.len() > domain.len()
            && host.ends_with(domain)
            && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
}

/// Path extension of the last segment, lowercased.
pub fn path_extension(url: &Url) -> Option<String> {
    let last = url.path_segments()?.next_back()?;
    let (_, ext) = last.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

/// Identifies a URL without any network access.
pub fn identify(url: &Url) -> SourceMatch {
    let host = url
        .host_str()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if let Some(def) = SOURCES
        .iter()
        .find(|d| d.domains.iter().any(|dom| host_matches(&host, dom)))
    {
        return SourceMatch::Known(def);
    }
    match path_extension(url) {
        Some(ext) if DIRECT_EXTS.contains(&ext.as_str()) => SourceMatch::Direct,
        Some(ext) if MANIFEST_EXTS.contains(&ext.as_str()) => SourceMatch::Manifest,
        _ => SourceMatch::Generic,
    }
}

pub fn by_id(id: &str) -> Option<&'static SourceDef> {
    SOURCES.iter().find(|d| d.id == id)
}

/// Recognises URLs that point at a playlist/collection rather than one item.
/// For YouTube `watch?v=…&list=…` this returns `None` (it's a single video that
/// happens to be in a playlist) — see [`playlist_of_video`].
pub fn is_playlist_url(url: &Url) -> bool {
    match identify(url) {
        SourceMatch::Known(d) if d.id == "youtube" => {
            let path = url.path();
            path.starts_with("/playlist")
                || (path.starts_with("/@") && !path.contains("/shorts/"))
                || path.starts_with("/channel/")
                || path.starts_with("/c/")
        }
        SourceMatch::Known(d) if d.id == "vimeo" => {
            url.path().starts_with("/showcase/") || url.path().starts_with("/album/")
        }
        SourceMatch::Known(d) if d.id == "soundcloud" => url.path().contains("/sets/"),
        SourceMatch::Known(d) if d.id == "bandcamp" => url.path().starts_with("/album/"),
        SourceMatch::Known(d) if d.id == "dailymotion" => url.path().starts_with("/playlist/"),
        _ => false,
    }
}

/// For a YouTube video opened from a playlist (`watch?v=X&list=Y`), returns the
/// playlist URL so the UI can offer "download the whole playlist instead".
pub fn playlist_of_video(url: &Url) -> Option<String> {
    if !matches!(identify(url), SourceMatch::Known(d) if d.id == "youtube")
        || !url.path().starts_with("/watch")
    {
        return None;
    }
    let list = url.query_pairs().find(|(k, _)| k == "list")?.1;
    if list.is_empty()
        || list.len() > 64
        || !list
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    // Mixes ("RD…") only exist relative to a video, so keep the watch form
    // (minus extras like `start_radio`/`index`). yt-dlp returns a finite list.
    if list.starts_with("RD") {
        let v = youtube_id(url)?;
        // "RDMM…" is the viewer's personal My Mix, which needs their account.
        // Offer the public Mix for this video instead.
        let list = if list.starts_with("RDMM") {
            format!("RD{v}")
        } else {
            list.to_string()
        };
        return Some(format!("https://www.youtube.com/watch?v={v}&list={list}"));
    }
    Some(format!("https://www.youtube.com/playlist?list={list}"))
}

/// A stable per-media key for duplicate detection where the site has one
/// (e.g. `youtube:dQw4w9WgXcQ` for every YouTube URL form of that video).
pub fn media_key(url: &Url) -> Option<String> {
    let SourceMatch::Known(def) = identify(url) else {
        return None;
    };
    match def.id {
        "youtube" => youtube_id(url).map(|id| format!("youtube:{id}")),
        "vimeo" => url
            .path_segments()?
            .find(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
            .map(|id| format!("vimeo:{id}")),
        _ => None,
    }
}

fn valid_yt_id(s: &str) -> bool {
    s.len() == 11
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Extracts the 11-character YouTube video ID from the common URL forms.
pub fn youtube_id(url: &Url) -> Option<String> {
    let host = url.host_str()?.to_ascii_lowercase();
    let mut segs = url.path_segments()?.filter(|s| !s.is_empty());
    let id = if host_matches(&host, "youtu.be") {
        segs.next().map(str::to_string)
    } else {
        match segs.next() {
            Some("watch") => url
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned()),
            Some("shorts" | "embed" | "live" | "v" | "e") => segs.next().map(str::to_string),
            _ => None,
        }
    }?;
    valid_yt_id(&id).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).expect("valid test url")
    }

    #[test]
    fn identifies_known_sites() {
        assert_eq!(
            identify(&u("https://www.youtube.com/watch?v=dQw4w9WgXcQ")).id(),
            "youtube"
        );
        assert_eq!(identify(&u("https://youtu.be/dQw4w9WgXcQ")).id(), "youtube");
        assert_eq!(
            identify(&u("https://music.youtube.com/watch?v=dQw4w9WgXcQ")).id(),
            "youtube"
        );
        assert_eq!(identify(&u("https://vm.tiktok.com/ZM123/")).id(), "tiktok");
        assert_eq!(identify(&u("https://twitter.com/a/status/1")).id(), "x");
        assert_eq!(identify(&u("https://clips.twitch.tv/Abc")).id(), "twitch");
        assert_eq!(identify(&u("https://v.redd.it/abc")).id(), "reddit");
        assert_eq!(
            identify(&u("https://artist.bandcamp.com/track/x")).id(),
            "bandcamp"
        );
    }

    #[test]
    fn no_suffix_confusion() {
        // "notyoutube.com" must not match "youtube.com".
        assert_eq!(
            identify(&u("https://notyoutube.com/watch?v=x")),
            SourceMatch::Generic
        );
        assert_eq!(
            identify(&u("https://youtube.com.evil.example/watch")),
            SourceMatch::Generic
        );
    }

    #[test]
    fn direct_and_manifest() {
        assert_eq!(
            identify(&u("https://cdn.example.org/media/clip.MP4?token=1")),
            SourceMatch::Direct
        );
        assert_eq!(
            identify(&u("https://cdn.example.org/song.flac")),
            SourceMatch::Direct
        );
        assert_eq!(
            identify(&u("https://cdn.example.org/live/index.m3u8")),
            SourceMatch::Manifest
        );
        assert_eq!(
            identify(&u("https://example.org/page.html")),
            SourceMatch::Generic
        );
        assert_eq!(identify(&u("https://example.org/")), SourceMatch::Generic);
    }

    #[test]
    fn youtube_ids() {
        for s in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
        ] {
            assert_eq!(media_key(&u(s)).as_deref(), Some("youtube:dQw4w9WgXcQ"), "{s}");
        }
        assert_eq!(youtube_id(&u("https://www.youtube.com/watch?v=bad")), None);
        assert_eq!(
            media_key(&u("https://vimeo.com/76979871")).as_deref(),
            Some("vimeo:76979871")
        );
    }

    #[test]
    fn playlists() {
        assert!(is_playlist_url(&u("https://www.youtube.com/playlist?list=PL123")));
        assert!(is_playlist_url(&u(
            "https://www.youtube.com/@BlenderStudio/videos"
        )));
        assert!(!is_playlist_url(&u(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL123"
        )));
        assert_eq!(
            playlist_of_video(&u("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLabc_-1")).as_deref(),
            Some("https://www.youtube.com/playlist?list=PLabc_-1")
        );
        // Mixes keep the watch form, extras are dropped, and the personal
        // "My Mix" (RDMM) becomes the public Mix for the video.
        assert_eq!(
            playlist_of_video(&u(
                "https://www.youtube.com/watch?v=IzvlNuKSgwA&list=RDMMIzvlNuKSgwA&start_radio=1"
            ))
            .as_deref(),
            Some("https://www.youtube.com/watch?v=IzvlNuKSgwA&list=RDIzvlNuKSgwA")
        );
        assert_eq!(
            playlist_of_video(&u("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=bad%22list")),
            None
        );
        assert!(is_playlist_url(&u("https://soundcloud.com/artist/sets/album")));
    }

    #[test]
    fn registry_is_consistent() {
        let mut ids: Vec<_> = SOURCES.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "duplicate source ids");
        for s in SOURCES {
            for d in s.domains {
                assert_eq!(*d, d.to_ascii_lowercase());
                assert!(!d.starts_with('.') && d.contains('.'));
            }
        }
    }
}
