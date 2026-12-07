//! User-facing error classification.
//!
//! Raw engine output (yt-dlp stderr, HTTP status, I/O errors) is mapped to a
//! small set of kinds with plain-language messages. Technical details are kept
//! separately for the log and the "Details" expander.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrorKind {
    InvalidUrl,
    Unsupported,
    Unavailable,
    Private,
    LoginRequired,
    AgeRestricted,
    Paywalled,
    GeoRestricted,
    Drm,
    LiveStream,
    BotCheck,
    RateLimited,
    Forbidden,
    FormatUnavailable,
    Network,
    Timeout,
    DiskFull,
    PermissionDenied,
    MissingEngine,
    MissingFfmpeg,
    MissingJsRuntime,
    ConversionFailed,
    ResumeRejected,
    Validation,
    Cancelled,
    Unknown,
}

impl ErrorKind {
    pub fn message(self) -> &'static str {
        use ErrorKind::*;
        match self {
            InvalidUrl => "That link isn't valid.",
            Unsupported => "This website or link type isn't supported.",
            Unavailable => "This media is unavailable — it may have been deleted or the link is wrong.",
            Private => {
                "This video or playlist is private (or was deleted). EmberGrab can only download public or unlisted media."
            }
            LoginRequired => {
                "This media requires signing in. EmberGrab only downloads media that is publicly accessible."
            }
            AgeRestricted => {
                "This media is age-restricted and requires signing in, which EmberGrab doesn't do."
            }
            Paywalled => "This media is for paying members or subscribers only.",
            GeoRestricted => "This media isn't available in your country.",
            Drm => "This media is DRM-protected. EmberGrab does not circumvent DRM.",
            LiveStream => {
                "Live streams and upcoming premieres can't be downloaded yet. Try again after it ends."
            }
            BotCheck => {
                "The site is asking to confirm you're not a bot. Wait a while before trying again; \
                 many downloads in a short time can trigger this."
            }
            RateLimited => "The site is limiting requests (too many requests). EmberGrab will retry later.",
            Forbidden => "The server refused access. The download link may have expired — try again.",
            FormatUnavailable => "The selected quality is no longer offered. Analyse the link again.",
            Network => "Network problem. Check your connection; EmberGrab will retry.",
            Timeout => "The server took too long to respond.",
            DiskFull => "There isn't enough free disk space.",
            PermissionDenied => {
                "EmberGrab can't write to the download folder. Choose another folder in Settings."
            }
            MissingEngine => {
                "The download engine (yt-dlp) isn't installed. Install it from Settings → Components."
            }
            MissingFfmpeg => "FFmpeg isn't installed. It's needed to merge, convert and validate media.",
            MissingJsRuntime => {
                "This site needs the JavaScript runtime component (Deno). Install it from Settings → Components."
            }
            ConversionFailed => "Converting the media failed.",
            ResumeRejected => "The server's file changed, so the download restarted from the beginning.",
            Validation => "The downloaded file failed validation (it's incomplete or unreadable).",
            Cancelled => "Cancelled.",
            Unknown => "Something went wrong.",
        }
    }

    /// Whether an automatic retry has a reasonable chance of succeeding.
    pub fn is_transient(self) -> bool {
        use ErrorKind::*;
        matches!(self, Network | Timeout | RateLimited | Forbidden | Validation)
    }

    /// Whether the user's "Retry" button makes sense.
    pub fn is_retryable(self) -> bool {
        use ErrorKind::*;
        !matches!(
            self,
            InvalidUrl | Unsupported | Private | Drm | Paywalled | Cancelled
        )
    }
}

/// A classified failure: kind plus the technical detail for logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub kind: ErrorKind,
    pub detail: String,
}

impl Failure {
    pub fn new(kind: ErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }
    pub fn user_message(&self) -> &'static str {
        self.kind.message()
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.kind.message(), self.detail)
    }
}

/// Classifies yt-dlp stderr output. Looks at `ERROR:` lines first, then the rest.
pub fn classify_ytdlp(stderr: &str) -> Failure {
    let error_lines: Vec<&str> = stderr.lines().filter(|l| l.contains("ERROR:")).collect();
    let detail = error_lines
        .last()
        .map(|l| l.trim().to_string())
        .or_else(|| {
            stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().to_string())
        })
        .unwrap_or_else(|| "no error output".into());
    let hay = if error_lines.is_empty() {
        stderr.to_ascii_lowercase()
    } else {
        error_lines.join("\n").to_ascii_lowercase()
    };
    Failure::new(classify_text(&hay), truncate(&detail, 600))
}

fn classify_text(t: &str) -> ErrorKind {
    use ErrorKind::*;
    let has = |needles: &[&str]| needles.iter().any(|n| t.contains(n));
    if has(&["unsupported url", "no suitable extractor"]) {
        Unsupported
    } else if has(&["drm protected", "drm-protected", "is drm", "the drm", "widevine"]) {
        Drm
    } else if has(&[
        "no supported javascript runtime",
        "js runtime",
        "javascript runtime",
    ]) {
        MissingJsRuntime
    } else if has(&[
        "ffmpeg not found",
        "ffprobe and ffmpeg not found",
        "ffmpeg is not installed",
        "you have requested merging",
    ]) {
        MissingFfmpeg
    } else if has(&[
        "confirm you\u{2019}re not a bot",
        "confirm you're not a bot",
        "not a bot",
    ]) {
        BotCheck
    } else if has(&[
        "sign in to confirm your age",
        "age-restricted",
        "age restricted",
        "inappropriate for some users",
    ]) {
        AgeRestricted
    } else if has(&[
        "private video",
        "this video is private",
        "is private",
        // YouTube's answer for private (or deleted) playlists without a login.
        "the playlist does not exist",
        "private account",
    ]) {
        Private
    } else if has(&[
        "members-only",
        "members only",
        "join this channel",
        "requires payment",
        "premium",
        "subscriber",
        "purchase",
    ]) {
        Paywalled
    } else if has(&[
        "in your country",
        "geo restrict",
        "geo-restrict",
        "georestrict",
        "not available from your location",
    ]) {
        GeoRestricted
    } else if has(&[
        "this live event will begin",
        "is_upcoming",
        "premieres in",
        "is live",
        "live stream",
        "livestream",
    ]) {
        LiveStream
    } else if has(&[
        "login required",
        "log in",
        "login",
        "sign in",
        "cookies",
        "authentication",
    ]) {
        LoginRequired
    } else if has(&[
        "requested format is not available",
        "requested format not available",
    ]) {
        FormatUnavailable
    } else if has(&["http error 429", "too many requests", "rate-limit", "rate limit"]) {
        RateLimited
    } else if has(&["http error 403", "forbidden", "http error 567"]) {
        Forbidden
    } else if has(&[
        "video unavailable",
        "has been removed",
        "no longer available",
        "does not exist",
        "http error 404",
        "not found",
        "deleted",
        "terminated",
    ]) {
        Unavailable
    } else if has(&[
        "no space left",
        "errno 28",
        "not enough space",
        "winerror 112",
        "disk full",
    ]) {
        DiskFull
    } else if has(&["permission denied", "winerror 5", "errno 13", "access is denied"]) {
        PermissionDenied
    } else if has(&["timed out", "timeout"]) {
        Timeout
    } else if has(&[
        "unable to download",
        "connection reset",
        "connection refused",
        "connection aborted",
        "getaddrinfo",
        "name resolution",
        "network is unreachable",
        "remote end closed",
        "ssl",
        "incompleteread",
        "urlopen error",
    ]) {
        Network
    } else {
        Unknown
    }
}

/// Classifies an HTTP status from the native downloader.
pub fn classify_http_status(status: u16) -> ErrorKind {
    match status {
        401 => ErrorKind::LoginRequired,
        402 => ErrorKind::Paywalled,
        403 => ErrorKind::Forbidden,
        404 | 410 => ErrorKind::Unavailable,
        408 => ErrorKind::Timeout,
        429 => ErrorKind::RateLimited,
        451 => ErrorKind::GeoRestricted,
        500..=599 => ErrorKind::Network,
        _ => ErrorKind::Unknown,
    }
}

/// Classifies a `std::io::Error` raised while writing files.
pub fn classify_io(err: &std::io::Error) -> ErrorKind {
    use std::io::ErrorKind as K;
    match err.kind() {
        K::PermissionDenied | K::ReadOnlyFilesystem => ErrorKind::PermissionDenied,
        K::StorageFull | K::QuotaExceeded => ErrorKind::DiskFull,
        K::TimedOut => ErrorKind::Timeout,
        K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe | K::UnexpectedEof => ErrorKind::Network,
        _ => {
            // Windows: ERROR_DISK_FULL (112), ERROR_HANDLE_DISK_FULL (39)
            match err.raw_os_error() {
                Some(112 | 39) => ErrorKind::DiskFull,
                Some(5) => ErrorKind::PermissionDenied,
                _ => ErrorKind::Unknown,
            }
        }
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(s: &str) -> ErrorKind {
        classify_ytdlp(s).kind
    }

    #[test]
    fn classifies_common_ytdlp_errors() {
        assert_eq!(
            k("ERROR: Unsupported URL: https://example.com/"),
            ErrorKind::Unsupported
        );
        assert_eq!(
            k("ERROR: [youtube] abc: Private video. Sign in if you've been granted access"),
            ErrorKind::Private,
        );
        assert_eq!(
            k("ERROR: [download] Got error: HTTP Error 567: Unknown Status. Giving up after 10 retries"),
            ErrorKind::Forbidden
        );
        assert_eq!(
            k("ERROR: [youtube:tab] PLabc: YouTube said: The playlist does not exist."),
            ErrorKind::Private
        );
        assert_eq!(
            k("ERROR: [youtube] abc: Video unavailable. This video has been removed by the uploader"),
            ErrorKind::Unavailable
        );
        assert_eq!(
            k(
                "ERROR: [youtube] abc: Sign in to confirm your age. This video may be inappropriate for some users."
            ),
            ErrorKind::AgeRestricted
        );
        assert_eq!(
            k("ERROR: [youtube] abc: Sign in to confirm you\u{2019}re not a bot. Use --cookies-from-browser"),
            ErrorKind::BotCheck
        );
        assert_eq!(
            k("ERROR: unable to download video data: HTTP Error 429: Too Many Requests"),
            ErrorKind::RateLimited
        );
        assert_eq!(
            k("ERROR: unable to download video data: HTTP Error 403: Forbidden"),
            ErrorKind::Forbidden
        );
        assert_eq!(
            k("ERROR: [youtube] abc: The uploader has not made this video available in your country"),
            ErrorKind::GeoRestricted
        );
        assert_eq!(k("ERROR: [Generic] This video is DRM protected"), ErrorKind::Drm);
        assert_eq!(
            k("ERROR: [youtube] abc: Join this channel to get access to members-only content"),
            ErrorKind::Paywalled
        );
        assert_eq!(
            k("ERROR: [youtube] abc: This live event will begin in 3 hours."),
            ErrorKind::LiveStream
        );
        assert_eq!(
            k("ERROR: [youtube] abc: Requested format is not available. Use --list-formats"),
            ErrorKind::FormatUnavailable
        );
        assert_eq!(
            k(
                "WARNING: [youtube] No supported JavaScript runtime could be found.\nERROR: [youtube] abc: n challenge solving failed: No supported JavaScript runtime"
            ),
            ErrorKind::MissingJsRuntime
        );
        assert_eq!(
            k("ERROR: You have requested merging of multiple formats but ffmpeg is not installed."),
            ErrorKind::MissingFfmpeg
        );
        assert_eq!(
            k("ERROR: unable to write data: [Errno 28] No space left on device"),
            ErrorKind::DiskFull
        );
        assert_eq!(
            k("ERROR: Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>"),
            ErrorKind::Network
        );
        assert_eq!(
            k(
                "ERROR: [instagram] abc: Requested content is not available, rate-limit reached or login required"
            ),
            ErrorKind::LoginRequired
        );
        assert_eq!(k("garbage"), ErrorKind::Unknown);
    }

    #[test]
    fn detail_is_last_error_line() {
        let f = classify_ytdlp("WARNING: x\nERROR: first\nsome trace\nERROR: second\n");
        assert_eq!(f.detail, "ERROR: second");
    }

    #[test]
    fn http_status() {
        assert_eq!(classify_http_status(404), ErrorKind::Unavailable);
        assert_eq!(classify_http_status(503), ErrorKind::Network);
        assert!(ErrorKind::Network.is_transient());
        assert!(!ErrorKind::Drm.is_retryable());
    }

    #[test]
    fn truncation_is_char_safe() {
        let s = "ж".repeat(1000);
        let t = truncate(&s, 7);
        assert!(t.ends_with('…'));
    }
}
