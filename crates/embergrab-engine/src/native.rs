//! Native Rust downloader for direct media files.
//!
//! - Resumes with `Range` + `If-Range` so a changed remote file is never
//!   stitched onto an old partial download: if the server's validator no
//!   longer matches it answers `200`, and EmberGrab restarts from zero.
//! - Reconnects on dropped connections and continues from the current offset.
//! - Verifies the final size against the server's advertised length.
//! - One connection per file — polite to servers.

use crate::net::RateLimiter;
use embergrab_core::errors::{ErrorKind, Failure, classify_http_status, classify_io};
use embergrab_core::media::{Backend, MediaFormat, MediaInfo};
use embergrab_core::sources::path_extension;
use futures_util::StreamExt;
use reqwest::StatusCode;
use reqwest::header::{
    ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_RANGE,
    LAST_MODIFIED, RANGE,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
use url::Url;

#[derive(Debug, Clone, PartialEq)]
pub struct DirectProbe {
    pub final_url: Url,
    pub content_type: Option<String>,
    pub length: Option<u64>,
    pub accept_ranges: bool,
    pub filename: Option<String>,
}

impl DirectProbe {
    pub fn is_html(&self) -> bool {
        self.content_type
            .as_deref()
            .is_some_and(|c| c.starts_with("text/html") || c.starts_with("application/xhtml"))
    }
    pub fn is_media(&self) -> bool {
        self.content_type
            .as_deref()
            .is_some_and(|c| c.starts_with("video/") || c.starts_with("audio/"))
    }
}

fn header_str(h: &reqwest::header::HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    h.get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `attachment; filename="x.mp4"` / `filename*=UTF-8''x%20y.mp4`
pub fn disposition_filename(value: &str) -> Option<String> {
    let mut plain = None;
    for part in value.split(';').map(str::trim) {
        if let Some(v) = part.strip_prefix("filename*=") {
            let v = v.trim_matches('"');
            let encoded = v.split_once("''").map(|(_, e)| e).unwrap_or(v);
            if let Ok(d) = percent_decode(encoded) {
                return Some(d);
            }
        } else if let Some(v) = part.strip_prefix("filename=") {
            plain = Some(v.trim_matches('"').to_string());
        }
    }
    plain.filter(|s| !s.is_empty())
}

fn percent_decode(s: &str) -> Result<String, ()> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h = std::str::from_utf8(&bytes[i + 1..i + 3]).map_err(|_| ())?;
            out.push(u8::from_str_radix(h, 16).map_err(|_| ())?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

/// Probes a direct URL with HEAD (falling back to a 1-byte ranged GET).
pub async fn probe(client: &reqwest::Client, url: &Url) -> Result<DirectProbe, Failure> {
    let net = |e: reqwest::Error| {
        Failure::new(
            if e.is_timeout() {
                ErrorKind::Timeout
            } else {
                ErrorKind::Network
            },
            e.to_string(),
        )
    };
    let mut resp = client.head(url.clone()).send().await.map_err(net)?;
    let mut ranged_get = false;
    if !resp.status().is_success() || resp.headers().get(CONTENT_LENGTH).is_none() {
        let r = client
            .get(url.clone())
            .header(RANGE, "bytes=0-0")
            .send()
            .await
            .map_err(net)?;
        if r.status().is_success() {
            resp = r;
            ranged_get = true;
        } else if !resp.status().is_success() {
            let st = r.status().as_u16();
            return Err(Failure::new(classify_http_status(st), format!("HTTP {st}")));
        }
    }
    let h = resp.headers();
    let mut length = header_str(h, CONTENT_LENGTH).and_then(|v| v.parse::<u64>().ok());
    let mut accept_ranges = header_str(h, ACCEPT_RANGES).is_some_and(|v| v.eq_ignore_ascii_case("bytes"));
    if ranged_get && resp.status() == StatusCode::PARTIAL_CONTENT {
        accept_ranges = true;
        length = header_str(h, CONTENT_RANGE)
            .and_then(|v| parse_content_range(&v))
            .and_then(|(_, total)| total);
    }
    Ok(DirectProbe {
        final_url: resp.url().clone(),
        content_type: header_str(h, CONTENT_TYPE).map(|c| c.to_ascii_lowercase()),
        length,
        accept_ranges,
        filename: header_str(h, CONTENT_DISPOSITION).and_then(|d| disposition_filename(&d)),
    })
}

const AUDIO_EXTS: &[&str] = &["mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wav"];

fn ext_from_mime(mime: &str) -> Option<&'static str> {
    Some(match mime.split(';').next().unwrap_or("").trim() {
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "video/quicktime" => "mov",
        "video/x-msvideo" => "avi",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/aac" => "aac",
        "audio/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        _ => return None,
    })
}

/// Builds a `MediaInfo` for a direct file. Codecs are unknown until the file
/// is downloaded and probed; EmberGrab never invents metadata.
pub fn media_info(original: &Url, p: &DirectProbe) -> MediaInfo {
    let name = p.filename.clone().or_else(|| {
        p.final_url
            .path_segments()
            .and_then(|mut s| s.next_back().map(String::from))
            .and_then(|s| percent_decode(&s).ok())
            .filter(|s| !s.is_empty())
    });
    let ext = name
        .as_deref()
        .and_then(|n| n.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()))
        .filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .or_else(|| path_extension(&p.final_url))
        .or_else(|| {
            p.content_type
                .as_deref()
                .and_then(ext_from_mime)
                .map(String::from)
        })
        .unwrap_or_else(|| "mp4".into());
    let title = name
        .as_deref()
        .map(|n| n.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(n).to_string())
        .unwrap_or_else(|| original.host_str().unwrap_or("download").to_string());
    let audio = AUDIO_EXTS.contains(&ext.as_str())
        || p.content_type.as_deref().is_some_and(|c| c.starts_with("audio/"));
    MediaInfo {
        id: format!("direct-{:x}", fxhash(original.as_str())),
        title,
        webpage_url: original.to_string(),
        extractor: "Direct".into(),
        backend: Backend::Native,
        uploader: None,
        duration: None,
        thumbnail: None,
        upload_date: None,
        is_live: false,
        was_live: false,
        artist: None,
        album: None,
        track: None,
        formats: vec![MediaFormat {
            id: "direct".into(),
            ext,
            vcodec: (!audio).then(|| "unknown".into()),
            acodec: Some("unknown".into()),
            width: None,
            height: None,
            fps: None,
            tbr: None,
            vbr: None,
            abr: None,
            asr: None,
            audio_channels: None,
            filesize: p.length,
            filesize_approx: false,
            protocol: Some(p.final_url.scheme().into()),
            language: None,
            language_preference: None,
            note: None,
            dynamic_range: None,
            drm: false,
        }],
        subtitles: Vec::new(),
    }
}

fn fxhash(s: &str) -> u64 {
    // FNV-1a — stable across runs, only used for an ID.
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// `bytes 100-199/1000` → (100, Some(1000))
pub fn parse_content_range(v: &str) -> Option<(u64, Option<u64>)> {
    let rest = v.trim().strip_prefix("bytes")?.trim();
    let (range, total) = rest.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    let total = total.trim().parse().ok();
    Some((start, total))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
struct ResumeMeta {
    url: String,
    etag: Option<String>,
    last_modified: Option<String>,
    total: Option<u64>,
}

/// Progress callback payload.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NativeOutcome {
    pub path: PathBuf,
    /// The server refused to resume and the download restarted.
    pub restarted: bool,
}

/// Moving-window speed meter.
pub struct SpeedMeter {
    samples: std::collections::VecDeque<(Instant, u64)>,
}

impl SpeedMeter {
    pub fn new() -> Self {
        Self {
            samples: Default::default(),
        }
    }
    pub fn push(&mut self, total_bytes: u64) -> f64 {
        let now = Instant::now();
        self.samples.push_back((now, total_bytes));
        while self.samples.len() > 2 && now.duration_since(self.samples[0].0) > Duration::from_secs(3) {
            self.samples.pop_front();
        }
        let (t0, b0) = self.samples[0];
        let dt = now.duration_since(t0).as_secs_f64();
        if dt < 0.2 {
            0.0
        } else {
            total_bytes.saturating_sub(b0) as f64 / dt
        }
    }
}

impl Default for SpeedMeter {
    fn default() -> Self {
        Self::new()
    }
}

const MAX_ATTEMPTS: u32 = 6;

/// Downloads `url` into `temp_dir/media.<ext>`; resumable across calls.
pub async fn download(
    client: &reqwest::Client,
    url: &Url,
    temp_dir: &Path,
    ext: &str,
    limiter: &RateLimiter,
    cancel: &CancellationToken,
    mut on_progress: impl FnMut(NativeProgress),
) -> Result<NativeOutcome, Failure> {
    let io = |e: std::io::Error| Failure::new(classify_io(&e), e.to_string());
    tokio::fs::create_dir_all(temp_dir).await.map_err(io)?;
    let part = temp_dir.join(format!("media.{ext}.part"));
    let done_path = temp_dir.join(format!("media.{ext}"));
    let meta_path = temp_dir.join("resume.json");

    let mut meta: ResumeMeta = match tokio::fs::read(&meta_path).await {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_default(),
        Err(_) => ResumeMeta::default(),
    };
    let mut offset = match tokio::fs::metadata(&part).await {
        Ok(m) if meta.url == url.as_str() => m.len(),
        _ => 0,
    };
    if offset == 0 {
        meta = ResumeMeta {
            url: url.to_string(),
            ..Default::default()
        };
    }
    let mut restarted = false;
    let mut attempts = 0;
    let mut meter = SpeedMeter::new();

    'outer: loop {
        if cancel.is_cancelled() {
            return Err(Failure::new(ErrorKind::Cancelled, "cancelled"));
        }
        attempts += 1;
        let mut req = client.get(url.clone());
        if offset > 0 {
            req = req.header(RANGE, format!("bytes={offset}-"));
            // Prefer a strong ETag; weak ETags aren't valid for If-Range.
            if let Some(etag) = meta.etag.as_ref().filter(|e| !e.starts_with("W/")) {
                req = req.header(IF_RANGE, etag.as_str());
            } else if let Some(lm) = &meta.last_modified {
                req = req.header(IF_RANGE, lm.as_str());
            } else {
                // No validator: can't prove the file is unchanged → restart.
                offset = 0;
                restarted = true;
                req = client.get(url.clone());
            }
        }
        let resp = tokio::select! {
            _ = cancel.cancelled() => return Err(Failure::new(ErrorKind::Cancelled, "cancelled")),
            r = req.send() => r,
        };
        let resp = match resp {
            Ok(r) => r,
            Err(e) if attempts < MAX_ATTEMPTS => {
                tracing::debug!("native download: request failed ({e}); retrying");
                backoff(attempts, cancel).await?;
                continue;
            }
            Err(e) => {
                return Err(Failure::new(
                    if e.is_timeout() {
                        ErrorKind::Timeout
                    } else {
                        ErrorKind::Network
                    },
                    e.to_string(),
                ));
            }
        };
        let status = resp.status();
        let h = resp.headers().clone();
        let append = match status {
            StatusCode::PARTIAL_CONTENT => {
                match header_str(&h, CONTENT_RANGE).and_then(|v| parse_content_range(&v)) {
                    Some((start, total)) if start == offset => {
                        if total.is_some() {
                            meta.total = total;
                        }
                        true
                    }
                    _ => {
                        // Server answered a different range than requested — don't trust it.
                        offset = 0;
                        restarted = true;
                        continue;
                    }
                }
            }
            StatusCode::OK => {
                if offset > 0 {
                    restarted = true;
                    tracing::info!("server ignored or rejected resume (file changed?); restarting from zero");
                }
                offset = 0;
                meta.total = header_str(&h, CONTENT_LENGTH).and_then(|v| v.parse().ok());
                false
            }
            StatusCode::RANGE_NOT_SATISFIABLE => {
                let total = header_str(&h, CONTENT_RANGE).and_then(|v| parse_content_range_unsatisfied(&v));
                if total.is_some_and(|t| t == offset) && offset > 0 {
                    break 'outer; // already complete
                }
                offset = 0;
                restarted = true;
                continue;
            }
            s => {
                let kind = classify_http_status(s.as_u16());
                if kind.is_transient() && attempts < MAX_ATTEMPTS {
                    backoff(attempts, cancel).await?;
                    continue;
                }
                return Err(Failure::new(kind, format!("HTTP {}", s.as_u16())));
            }
        };
        meta.etag = header_str(&h, ETAG).or(meta.etag.take().filter(|_| append));
        meta.last_modified = header_str(&h, LAST_MODIFIED).or(meta.last_modified.take().filter(|_| append));
        if let Ok(j) = serde_json::to_vec(&meta) {
            let _ = tokio::fs::write(&meta_path, j).await;
        }

        let mut file = if append {
            tokio::fs::OpenOptions::new()
                .append(true)
                .open(&part)
                .await
                .map_err(io)?
        } else {
            tokio::fs::File::create(&part).await.map_err(io)?
        };
        let mut file_buf = tokio::io::BufWriter::with_capacity(256 * 1024, &mut file);
        let mut stream = resp.bytes_stream();
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        loop {
            let next = tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = file_buf.flush().await;
                    return Err(Failure::new(ErrorKind::Cancelled, "cancelled"));
                }
                n = stream.next() => n,
            };
            match next {
                Some(Ok(chunk)) => {
                    limiter.acquire(chunk.len()).await;
                    file_buf.write_all(&chunk).await.map_err(io)?;
                    offset += chunk.len() as u64;
                    if last_emit.elapsed() >= Duration::from_millis(250) {
                        let speed = meter.push(offset);
                        on_progress(NativeProgress {
                            downloaded: offset,
                            total: meta.total,
                            speed,
                        });
                        last_emit = Instant::now();
                    }
                }
                Some(Err(e)) => {
                    file_buf.flush().await.map_err(io)?;
                    if attempts < MAX_ATTEMPTS {
                        tracing::debug!("native download: stream error ({e}); reconnecting at {offset}");
                        backoff(attempts, cancel).await?;
                        continue 'outer;
                    }
                    return Err(Failure::new(ErrorKind::Network, e.to_string()));
                }
                None => break,
            }
        }
        file_buf.flush().await.map_err(io)?;
        drop(file_buf);
        file.sync_all().await.map_err(io)?;
        match meta.total {
            Some(t) if offset < t => {
                if attempts < MAX_ATTEMPTS {
                    backoff(attempts, cancel).await?;
                    continue;
                }
                return Err(Failure::new(
                    ErrorKind::Validation,
                    format!("incomplete: {offset} of {t} bytes"),
                ));
            }
            Some(t) if offset > t => {
                return Err(Failure::new(
                    ErrorKind::Validation,
                    format!("received more data than expected ({offset} > {t})"),
                ));
            }
            _ => break,
        }
    }
    on_progress(NativeProgress {
        downloaded: offset,
        total: meta.total.or(Some(offset)),
        speed: 0.0,
    });
    tokio::fs::rename(&part, &done_path).await.map_err(io)?;
    let _ = tokio::fs::remove_file(&meta_path).await;
    Ok(NativeOutcome {
        path: done_path,
        restarted,
    })
}

fn parse_content_range_unsatisfied(v: &str) -> Option<u64> {
    // "bytes */1000"
    v.trim()
        .strip_prefix("bytes")?
        .trim()
        .strip_prefix("*/")?
        .trim()
        .parse()
        .ok()
}

async fn backoff(attempt: u32, cancel: &CancellationToken) -> Result<(), Failure> {
    let d = Duration::from_millis(500 * 2u64.pow(attempt.min(5)));
    tokio::select! {
        _ = cancel.cancelled() => Err(Failure::new(ErrorKind::Cancelled, "cancelled")),
        _ = tokio::time::sleep(d) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range() {
        assert_eq!(parse_content_range("bytes 100-199/1000"), Some((100, Some(1000))));
        assert_eq!(parse_content_range("bytes 0-0/*"), Some((0, None)));
        assert_eq!(parse_content_range("items 1-2/3"), None);
        assert_eq!(parse_content_range_unsatisfied("bytes */1000"), Some(1000));
    }

    #[test]
    fn disposition() {
        assert_eq!(
            disposition_filename("attachment; filename=\"clip.mp4\"").as_deref(),
            Some("clip.mp4")
        );
        assert_eq!(
            disposition_filename("attachment; filename*=UTF-8''na%C3%AFve%20clip.mp4").as_deref(),
            Some("naïve clip.mp4")
        );
        assert_eq!(disposition_filename("inline").as_deref(), None);
    }

    #[test]
    fn media_info_from_direct_probe() {
        let url = Url::parse("https://cdn.example.org/media/Big%20Buck%20Bunny.mp4?x=1").expect("url");
        let p = DirectProbe {
            final_url: url.clone(),
            content_type: Some("video/mp4".into()),
            length: Some(1234),
            accept_ranges: true,
            filename: None,
        };
        let m = media_info(&url, &p);
        assert_eq!(m.title, "Big Buck Bunny");
        assert_eq!(m.formats[0].ext, "mp4");
        assert_eq!(m.formats[0].filesize, Some(1234));
        assert!(m.formats[0].has_video());
        let a = Url::parse("https://cdn.example.org/get?id=7").expect("url");
        let p = DirectProbe {
            final_url: a.clone(),
            content_type: Some("audio/mpeg".into()),
            length: None,
            accept_ranges: false,
            filename: Some("Song.mp3".into()),
        };
        let m = media_info(&a, &p);
        assert_eq!(m.title, "Song");
        assert!(!m.formats[0].has_video());
    }
}
