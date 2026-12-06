//! yt-dlp integration: JSON parsing, argument building, progress protocol.
//!
//! yt-dlp is EmberGrab's site-extraction engine. Everything here is pure and
//! unit-tested; the engine crate runs the process. Arguments are always built
//! as a vector (never a shell string), user configuration and yt-dlp plugins
//! are disabled, and the URL is placed after `--` so it can never be parsed
//! as an option.

use crate::media::{Analysis, Backend, MediaFormat, MediaInfo, PlaylistEntry, PlaylistInfo, SubtitleTrack};
use serde_json::Value;
use std::path::Path;

/// Marker prefixes for EmberGrab's machine-readable lines on stdout.
pub const PROGRESS_PREFIX: &str = "EGP ";
pub const POSTPROCESS_PREFIX: &str = "EGPP ";
pub const FILE_PREFIX: &str = "EGFILE ";

/// Base name of the media file inside a job's temporary directory.
pub const TEMP_STEM: &str = "media";

// ---------------------------------------------------------------------------
// JSON parsing
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("the extraction engine returned invalid data: {0}")]
    Json(String),
    #[error("the extraction engine returned no media")]
    Empty,
}

fn s(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
fn f(v: &Value, key: &str) -> Option<f64> {
    match v.get(key)? {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}
fn u(v: &Value, key: &str) -> Option<u64> {
    f(v, key).filter(|x| *x >= 0.0).map(|x| x as u64)
}
fn b(v: &Value, key: &str) -> bool {
    matches!(v.get(key), Some(Value::Bool(true)))
}

/// Codec field: `"none"` means "stream absent"; missing/null means "unknown".
enum Codec {
    Absent,
    Unknown,
    Known(String),
}
fn codec(v: &Value, key: &str) -> Codec {
    match v.get(key) {
        Some(Value::String(c)) if c == "none" => Codec::Absent,
        Some(Value::String(c)) if !c.is_empty() => Codec::Known(c.clone()),
        _ => Codec::Unknown,
    }
}

const AUDIO_EXTS: &[&str] = &["mp3", "m4a", "aac", "opus", "ogg", "oga", "flac", "wav", "weba"];

fn parse_format(fv: &Value) -> Option<MediaFormat> {
    let id = s(fv, "format_id")?;
    let ext = s(fv, "ext").unwrap_or_else(|| "unknown_video".into());
    if ext == "mhtml" {
        return None; // storyboard images
    }
    let audio_ext = AUDIO_EXTS.contains(&ext.as_str());
    let (vcodec, acodec) = match (codec(fv, "vcodec"), codec(fv, "acodec")) {
        (Codec::Absent, Codec::Absent) => return None,
        (v, a) => {
            let v = match v {
                Codec::Known(c) => Some(c),
                Codec::Absent => None,
                // Unknown: assume present unless it's clearly an audio file.
                Codec::Unknown => (!audio_ext).then(|| "unknown".to_string()),
            };
            let a = match a {
                Codec::Known(c) => Some(c),
                Codec::Absent => None,
                Codec::Unknown => Some("unknown".to_string()),
            };
            (v, a)
        }
    };
    let (filesize, approx) = match (u(fv, "filesize"), u(fv, "filesize_approx")) {
        (Some(x), _) if x > 0 => (Some(x), false),
        (_, Some(x)) if x > 0 => (Some(x), true),
        _ => (None, false),
    };
    let drm = match fv.get("has_drm") {
        Some(Value::Bool(b)) => *b,
        // "maybe" — treat as DRM: we never attempt protected streams.
        Some(Value::String(s)) => s == "maybe",
        _ => false,
    };
    Some(MediaFormat {
        id,
        ext,
        vcodec,
        acodec,
        width: u(fv, "width").map(|x| x as u32),
        height: u(fv, "height").map(|x| x as u32),
        fps: f(fv, "fps").map(|x| x as f32),
        tbr: f(fv, "tbr").map(|x| x as f32),
        vbr: f(fv, "vbr").map(|x| x as f32),
        abr: f(fv, "abr").map(|x| x as f32),
        asr: u(fv, "asr").map(|x| x as u32),
        audio_channels: u(fv, "audio_channels").map(|x| x as u32),
        filesize,
        filesize_approx: approx,
        protocol: s(fv, "protocol"),
        language: s(fv, "language"),
        language_preference: f(fv, "language_preference").map(|x| x as i32),
        note: s(fv, "format_note"),
        dynamic_range: s(fv, "dynamic_range"),
        drm,
    })
}

fn parse_subs(v: &Value, key: &str, auto: bool) -> Vec<SubtitleTrack> {
    let Some(map) = v.get(key).and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out: Vec<SubtitleTrack> = map
        .iter()
        // live_chat is a JSON chat replay, not a subtitle track.
        .filter(|(lang, _)| lang.as_str() != "live_chat" && !lang.is_empty() && lang.len() <= 35)
        .filter_map(|(lang, list)| {
            let list = list.as_array()?;
            let formats: Vec<String> = list.iter().filter_map(|e| s(e, "ext")).collect();
            if formats.is_empty() {
                return None;
            }
            let name = list.iter().find_map(|e| s(e, "name"));
            Some(SubtitleTrack {
                lang: lang.clone(),
                name,
                auto,
                formats,
            })
        })
        .collect();
    out.sort_by(|a, b| a.lang.cmp(&b.lang));
    out
}

fn best_thumbnail(v: &Value, max_width: u64) -> Option<String> {
    if let Some(list) = v.get("thumbnails").and_then(Value::as_array) {
        // Prefer the largest thumbnail not wider than max_width; then any.
        let mut best: Option<(u64, String)> = None;
        for t in list {
            let Some(url) = s(t, "url") else { continue };
            if !url.starts_with("https://") && !url.starts_with("http://") {
                continue;
            }
            let w = u(t, "width").unwrap_or(0);
            let score = if w == 0 {
                1
            } else if w <= max_width {
                w + 10
            } else {
                5
            };
            if best.as_ref().is_none_or(|(bs, _)| score >= *bs) {
                best = Some((score, url));
            }
        }
        if let Some((_, url)) = best {
            return Some(url);
        }
    }
    s(v, "thumbnail").filter(|t| t.starts_with("https://") || t.starts_with("http://"))
}

fn parse_media(v: &Value) -> Result<MediaInfo, ParseError> {
    let mut formats: Vec<MediaFormat> = v
        .get("formats")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_format).collect())
        .unwrap_or_default();
    if formats.is_empty() {
        // Single-format result: format fields live at the top level.
        if let Some(mut fmt) = parse_format(v).or_else(|| {
            let mut synthetic = v.clone();
            synthetic
                .as_object_mut()?
                .insert("format_id".into(), Value::String("0".into()));
            parse_format(&synthetic)
        }) {
            if fmt.id.is_empty() {
                fmt.id = "0".into();
            }
            formats.push(fmt);
        }
    }
    let id = s(v, "id").ok_or(ParseError::Empty)?;
    let title = s(v, "title")
        .or_else(|| s(v, "fulltitle"))
        .unwrap_or_else(|| id.clone());
    let live_status = s(v, "live_status").unwrap_or_default();
    let artist = s(v, "artist").or_else(|| {
        v.get("artists")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(|x| x.as_str().map(String::from))
    });
    let mut subtitles = parse_subs(v, "subtitles", false);
    let manual: Vec<String> = subtitles.iter().map(|t| t.lang.clone()).collect();
    subtitles.extend(
        parse_subs(v, "automatic_captions", true)
            .into_iter()
            .filter(|t| !manual.contains(&t.lang)),
    );
    Ok(MediaInfo {
        id,
        title,
        webpage_url: s(v, "webpage_url")
            .or_else(|| s(v, "original_url"))
            .or_else(|| s(v, "url"))
            .unwrap_or_default(),
        extractor: s(v, "extractor_key")
            .or_else(|| s(v, "extractor"))
            .unwrap_or_else(|| "Generic".into()),
        backend: Backend::YtDlp,
        uploader: s(v, "uploader")
            .or_else(|| s(v, "channel"))
            .or_else(|| s(v, "creator")),
        duration: f(v, "duration").filter(|d| *d > 0.0),
        thumbnail: best_thumbnail(v, 1280),
        upload_date: s(v, "upload_date"),
        is_live: b(v, "is_live") || live_status == "is_live" || live_status == "is_upcoming",
        was_live: b(v, "was_live") || live_status == "was_live" || live_status == "post_live",
        artist,
        album: s(v, "album"),
        track: s(v, "track"),
        formats,
        subtitles,
    })
}

fn parse_playlist(v: &Value) -> Result<PlaylistInfo, ParseError> {
    let entries = v
        .get("entries")
        .and_then(Value::as_array)
        .ok_or(ParseError::Empty)?;
    let mut out = Vec::new();
    for e in entries.iter().filter(|e| e.is_object()) {
        let url = s(e, "url")
            .or_else(|| s(e, "webpage_url"))
            .or_else(|| s(e, "original_url"));
        let Some(url) = url.filter(|u| u.starts_with("https://") || u.starts_with("http://")) else {
            continue;
        };
        let title = s(e, "title");
        // Deleted/private items show up with placeholder titles; keep them but they'll fail clearly.
        out.push(PlaylistEntry {
            index: out.len() + 1,
            id: s(e, "id"),
            url,
            title,
            duration: f(e, "duration").filter(|d| *d > 0.0),
            thumbnail: best_thumbnail(e, 480),
            uploader: s(e, "uploader").or_else(|| s(e, "channel")),
        });
    }
    Ok(PlaylistInfo {
        id: s(v, "id").unwrap_or_default(),
        title: s(v, "title").unwrap_or_else(|| "Playlist".into()),
        webpage_url: s(v, "webpage_url")
            .or_else(|| s(v, "original_url"))
            .unwrap_or_default(),
        extractor: s(v, "extractor_key")
            .or_else(|| s(v, "extractor"))
            .unwrap_or_else(|| "Generic".into()),
        uploader: s(v, "uploader").or_else(|| s(v, "channel")),
        entries: out,
    })
}

/// Parses the output of `yt-dlp -J`.
pub fn parse_analysis(json: &str) -> Result<Analysis, ParseError> {
    let v: Value = serde_json::from_str(json.trim()).map_err(|e| ParseError::Json(e.to_string()))?;
    if !v.is_object() {
        return Err(ParseError::Empty);
    }
    match v.get("_type").and_then(Value::as_str) {
        Some("playlist" | "multi_video") => {
            let pl = parse_playlist(&v)?;
            // A "playlist" with exactly one resolved video is really a single item.
            if pl.entries.is_empty() {
                return Err(ParseError::Empty);
            }
            Ok(Analysis::Playlist(pl))
        }
        _ => Ok(Analysis::Media(Box::new(parse_media(&v)?))),
    }
}

// ---------------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------------

/// Paths to external components and global knobs used for every invocation.
#[derive(Debug, Clone, Default)]
pub struct EngineEnv<'a> {
    pub ffmpeg_dir: Option<&'a Path>,
    pub deno: Option<&'a Path>,
    pub cache_dir: Option<&'a Path>,
}

fn common_args(env: &EngineEnv<'_>, args: &mut Vec<String>) {
    args.extend(
        [
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-color",
            "--socket-timeout",
            "30",
        ]
        .map(String::from),
    );
    if let Some(dir) = env.ffmpeg_dir {
        args.push("--ffmpeg-location".into());
        args.push(dir.display().to_string());
    }
    if let Some(deno) = env.deno {
        args.push("--js-runtimes".into());
        args.push(format!("deno:{}", deno.display()));
    }
    match env.cache_dir {
        Some(dir) => {
            args.push("--cache-dir".into());
            args.push(dir.display().to_string());
        }
        None => args.push("--no-cache-dir".into()),
    }
}

/// `yt-dlp -J` arguments for analysing a URL.
/// Most entries read from one playlist.
pub const MAX_PLAYLIST_ITEMS: usize = 500;
/// Most entries read from an auto-generated YouTube Mix.
pub const MAX_MIX_ITEMS: usize = 50;

pub fn analysis_args(url: &str, env: &EngineEnv<'_>, single_item: bool) -> Vec<String> {
    let mut a = vec!["-J".to_string(), "--flat-playlist".to_string()];
    if single_item {
        a.push("--no-playlist".into());
    } else {
        // Safety net for huge channels; YouTube Mixes are practically endless.
        let cap = if url.contains("list=RD") {
            MAX_MIX_ITEMS
        } else {
            MAX_PLAYLIST_ITEMS
        };
        a.push("--playlist-end".into());
        a.push(cap.to_string());
    }
    common_args(env, &mut a);
    a.push("--".into());
    a.push(url.into());
    a
}

/// Subtitle part of a download request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubtitleArgs {
    pub manual_langs: Vec<String>,
    pub auto_langs: Vec<String>,
    /// Output conversion: `srt`, `vtt`, `ass`; `None` keeps the source format.
    pub convert_to: Option<String>,
}

/// Everything needed to build a download command line.
#[derive(Debug, Clone)]
pub struct DownloadArgs<'a> {
    pub url: &'a str,
    pub format_selector: &'a str,
    pub merge_output_format: Option<&'a str>,
    pub temp_dir: &'a Path,
    pub subtitles: SubtitleArgs,
    pub write_thumbnail: bool,
    pub embed_metadata: bool,
    pub rate_limit: Option<u64>,
    pub concurrent_fragments: u32,
}

/// Progress template fields, `|`-separated. Missing values print as `NA`.
const PROGRESS_TEMPLATE: &str = "download:EGP %(progress.status)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress.fragment_index)s|%(progress.fragment_count)s|%(info.format_id)s";
const POSTPROCESS_TEMPLATE: &str = "postprocess:EGPP %(progress.status)s|%(progress.postprocessor)s";

pub fn download_args(d: &DownloadArgs<'_>, env: &EngineEnv<'_>) -> Vec<String> {
    let tmp = d.temp_dir.display().to_string();
    let mut a: Vec<String> = Vec::with_capacity(48);
    a.extend(
        [
            "--no-playlist",
            "--newline",
            "--progress",
            "--no-simulate",
            "--no-mtime",
            "--continue",
        ]
        .map(String::from),
    );
    common_args(env, &mut a);
    a.extend([
        "-f".into(),
        d.format_selector.into(),
        "-o".into(),
        format!("{tmp}{}{TEMP_STEM}.%(ext)s", std::path::MAIN_SEPARATOR),
        "--retries".into(),
        "10".into(),
        "--fragment-retries".into(),
        "10".into(),
        "-N".into(),
        d.concurrent_fragments.clamp(1, 8).to_string(),
        "--progress-template".into(),
        PROGRESS_TEMPLATE.into(),
        "--progress-template".into(),
        POSTPROCESS_TEMPLATE.into(),
        "--print".into(),
        format!("after_move:{FILE_PREFIX}%(filepath)s"),
    ]);
    if let Some(m) = d.merge_output_format {
        a.push("--merge-output-format".into());
        a.push(m.into());
    }
    if let Some(r) = d.rate_limit.filter(|r| *r > 0) {
        a.push("--limit-rate".into());
        a.push(r.to_string());
    }
    let subs = &d.subtitles;
    let manual: Vec<String> = subs.manual_langs.iter().filter_map(|l| lang_pattern(l)).collect();
    let auto: Vec<String> = subs.auto_langs.iter().filter_map(|l| lang_pattern(l)).collect();
    if !manual.is_empty() || !auto.is_empty() {
        if !manual.is_empty() {
            a.push("--write-subs".into());
        }
        if !auto.is_empty() {
            a.push("--write-auto-subs".into());
        }
        let mut langs: Vec<String> = Vec::new();
        for l in manual.into_iter().chain(auto) {
            if !langs.contains(&l) {
                langs.push(l);
            }
        }
        a.push("--sub-langs".into());
        a.push(langs.join(","));
        a.push("--sub-format".into());
        a.push(match subs.convert_to.as_deref() {
            Some("srt") => "srt/vtt/best".into(),
            Some("ass") => "ass/vtt/best".into(),
            _ => "vtt/srt/best".into(),
        });
        if let Some(c) = &subs.convert_to {
            a.push("--convert-subs".into());
            a.push(c.clone());
        }
    }
    if d.write_thumbnail {
        a.extend(["--write-thumbnail", "--convert-thumbnails", "jpg"].map(String::from));
    }
    if d.embed_metadata {
        a.push("--embed-metadata".into());
    }
    a.push("--".into());
    a.push(d.url.into());
    a
}

/// `--sub-langs` takes comma-separated regexes. Language codes are whitelisted to
/// `[A-Za-z0-9_-]` so remote metadata can never inject a pattern or a separator.
fn lang_pattern(s: &str) -> Option<String> {
    if s.is_empty()
        || s.len() > 35
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    Some(format!("^{s}$"))
}

// ---------------------------------------------------------------------------
// Progress protocol
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ProgressLine {
    pub status: String,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
    pub total_estimate: Option<u64>,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
    pub fragment_index: Option<u64>,
    pub fragment_count: Option<u64>,
    pub format_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OutputLine {
    Progress(ProgressLine),
    PostProcess { status: String, processor: String },
    File(String),
    Other(String),
}

fn na_f64(s: &str) -> Option<f64> {
    if s == "NA" || s == "None" {
        None
    } else {
        s.trim()
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x >= 0.0)
    }
}

pub fn parse_output_line(line: &str) -> OutputLine {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(rest) = line.strip_prefix(PROGRESS_PREFIX) {
        let p: Vec<&str> = rest.split('|').collect();
        if p.len() >= 9 {
            return OutputLine::Progress(ProgressLine {
                status: p[0].to_string(),
                downloaded: na_f64(p[1]).map(|x| x as u64),
                total: na_f64(p[2]).map(|x| x as u64),
                total_estimate: na_f64(p[3]).map(|x| x as u64),
                speed: na_f64(p[4]),
                eta: na_f64(p[5]),
                fragment_index: na_f64(p[6]).map(|x| x as u64),
                fragment_count: na_f64(p[7]).map(|x| x as u64),
                format_id: Some(p[8..].join("|")).filter(|s| s != "NA" && !s.is_empty()),
            });
        }
    } else if let Some(rest) = line.strip_prefix(POSTPROCESS_PREFIX) {
        let (status, processor) = rest.split_once('|').unwrap_or((rest, ""));
        return OutputLine::PostProcess {
            status: status.into(),
            processor: processor.into(),
        };
    } else if let Some(path) = line.strip_prefix(FILE_PREFIX) {
        return OutputLine::File(path.to_string());
    }
    OutputLine::Other(line.to_string())
}

/// User-facing label for a yt-dlp postprocessor name.
pub fn postprocessor_label(name: &str) -> &'static str {
    match name {
        "Merger" => "Merging video and audio",
        "FFmpegMetadata" | "Metadata" => "Writing metadata",
        "FFmpegSubtitlesConvertor" | "SubtitlesConvertor" => "Converting subtitles",
        "FFmpegThumbnailsConvertor" | "ThumbnailsConvertor" => "Preparing thumbnail",
        "FFmpegFixupM3u8"
        | "FFmpegFixupM4a"
        | "FFmpegFixupStretched"
        | "FFmpegFixupDuplicateMoov"
        | "FFmpegFixupTimestamp"
        | "FFmpegFixupDuration" => "Fixing up container",
        "MoveFiles" | "MoveFilesAfterDownload" => "Finishing",
        _ => "Processing",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::VideoCodec;

    const VIDEO_JSON: &str = include_str!("../tests/fixtures/ytdlp_video.json");
    const PLAYLIST_JSON: &str = include_str!("../tests/fixtures/ytdlp_playlist.json");
    const DIRECT_JSON: &str = include_str!("../tests/fixtures/ytdlp_generic_single.json");

    #[test]
    fn parses_video() {
        let Analysis::Media(m) = parse_analysis(VIDEO_JSON).expect("parse") else {
            panic!("expected media")
        };
        assert_eq!(m.id, "aqz-KE-bpKQ");
        assert_eq!(
            m.title,
            "Big Buck Bunny 60fps 4K - Official Blender Foundation Short Film"
        );
        assert_eq!(m.extractor, "Youtube");
        assert_eq!(m.duration, Some(635.0));
        assert!(!m.is_live);
        // storyboard (mhtml) dropped; DRM format kept but flagged
        assert!(m.formats.iter().all(|f| f.ext != "mhtml"));
        assert!(m.formats.iter().any(|f| f.drm));
        assert_eq!(m.available_qualities(), vec![2160, 1080, 720, 360]);
        let f137 = m.formats.iter().find(|f| f.id == "137").expect("137");
        assert_eq!(f137.video_codec(), Some(VideoCodec::H264));
        assert!(!f137.has_audio());
        assert_eq!(f137.filesize, Some(150_000_000));
        let f251 = m.formats.iter().find(|f| f.id == "251").expect("251");
        assert!(f251.filesize_approx);
        // subtitles: manual en + auto de (auto en suppressed because manual exists); live_chat dropped
        let langs: Vec<_> = m.subtitles.iter().map(|s| (s.lang.as_str(), s.auto)).collect();
        assert_eq!(langs, vec![("en", false), ("de", true)]);
        assert_eq!(
            m.thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg")
        );
    }

    #[test]
    fn parses_playlist() {
        let Analysis::Playlist(p) = parse_analysis(PLAYLIST_JSON).expect("parse") else {
            panic!("expected playlist")
        };
        assert_eq!(p.title, "Blender Open Movies");
        // null entry and non-http entry skipped
        assert_eq!(p.entries.len(), 2);
        assert_eq!(p.entries[1].index, 2);
        assert_eq!(p.entries[0].duration, Some(635.0));
    }

    #[test]
    fn parses_single_format_result() {
        let Analysis::Media(m) = parse_analysis(DIRECT_JSON).expect("parse") else {
            panic!()
        };
        assert_eq!(m.formats.len(), 1);
        assert!(m.formats[0].has_video() && m.formats[0].has_audio());
        assert_eq!(m.extractor, "Generic");
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(parse_analysis("not json"), Err(ParseError::Json(_))));
        assert_eq!(parse_analysis("[]"), Err(ParseError::Empty));
        assert_eq!(parse_analysis("{}"), Err(ParseError::Empty));
    }

    #[test]
    fn analysis_args_are_safe() {
        let env = EngineEnv::default();
        let a = analysis_args("--exec=calc", &env, false);
        let dd = a.iter().position(|x| x == "--").expect("--");
        assert_eq!(a[dd + 1], "--exec=calc");
        assert_eq!(dd, a.len() - 2);
        assert!(a.contains(&"--ignore-config".to_string()));
        assert!(a.contains(&"--no-plugin-dirs".to_string()));
    }

    #[test]
    fn download_args_shape() {
        let tmp = Path::new("C:/dl/.embergrab-tmp/7");
        let deno = Path::new("C:/tools/deno.exe");
        let env = EngineEnv {
            deno: Some(deno),
            ..Default::default()
        };
        let a = download_args(
            &DownloadArgs {
                url: "https://youtu.be/aqz-KE-bpKQ",
                format_selector: "137+140",
                merge_output_format: Some("mp4"),
                temp_dir: tmp,
                subtitles: SubtitleArgs {
                    manual_langs: vec!["en".into()],
                    auto_langs: vec!["de".into()],
                    convert_to: Some("srt".into()),
                },
                write_thumbnail: true,
                embed_metadata: true,
                rate_limit: Some(1_000_000),
                concurrent_fragments: 3,
            },
            &env,
        );
        let joined = a.join(" ");
        assert!(joined.contains("-f 137+140"));
        assert!(joined.contains("--merge-output-format mp4"));
        assert!(joined.contains("--sub-langs ^en$,^de$"));
        assert!(joined.contains("--convert-subs srt"));
        assert!(joined.contains("--limit-rate 1000000"));
        assert!(joined.contains("--js-runtimes deno:C:/tools/deno.exe"));
        assert_eq!(a.last().map(String::as_str), Some("https://youtu.be/aqz-KE-bpKQ"));
        assert_eq!(a[a.len() - 2], "--");
    }

    #[test]
    fn sub_lang_whitelist() {
        assert_eq!(lang_pattern("en-US").as_deref(), Some("^en-US$"));
        assert_eq!(lang_pattern(".*"), None);
        assert_eq!(lang_pattern("en,de"), None);
        assert_eq!(lang_pattern(""), None);
    }

    #[test]
    fn progress_lines() {
        let l = parse_output_line("EGP downloading|1048576|10485760|NA|524288.5|17|NA|NA|137\r\n");
        let OutputLine::Progress(p) = l else { panic!() };
        assert_eq!(p.downloaded, Some(1_048_576));
        assert_eq!(p.total, Some(10_485_760));
        assert_eq!(p.total_estimate, None);
        assert_eq!(p.speed, Some(524_288.5));
        assert_eq!(p.format_id.as_deref(), Some("137"));

        let l = parse_output_line("EGP downloading|5000|NA|90000.0|NA|NA|3|40|hls-720p");
        let OutputLine::Progress(p) = l else { panic!() };
        assert_eq!(p.total_estimate, Some(90_000));
        assert_eq!(p.fragment_count, Some(40));

        assert_eq!(
            parse_output_line("EGPP started|Merger"),
            OutputLine::PostProcess {
                status: "started".into(),
                processor: "Merger".into()
            }
        );
        assert_eq!(
            parse_output_line("EGFILE C:\\dl\\media.mp4"),
            OutputLine::File("C:\\dl\\media.mp4".into())
        );
        assert!(matches!(
            parse_output_line("[youtube] Extracting URL"),
            OutputLine::Other(_)
        ));
        // malformed progress line degrades to Other, not a panic
        assert!(matches!(parse_output_line("EGP x|y"), OutputLine::Other(_)));
    }
}
