//! FFmpeg / FFprobe: probing, conversion and validation.
//!
//! Conversion always prefers stream copy: a stream is only re-encoded when the
//! target container can't hold its codec (or an explicit lossy bitrate/format
//! change was requested). The argument builder is pure and unit-tested.

use crate::process::{self, ManagedChild};
use embergrab_core::errors::{ErrorKind, Failure};
use embergrab_core::media::{AudioCodec, AudioFormat, Container, VideoCodec};
use embergrab_core::planner::{QualityImpact, original_audio_ext};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncBufReadExt;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Video,
    Audio,
    Subtitle,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StreamInfo {
    pub index: u32,
    pub kind: StreamKind,
    pub codec: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub attached_pic: bool,
    pub language: Option<String>,
    pub bit_rate: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProbeInfo {
    pub duration: Option<f64>,
    pub format_name: String,
    pub streams: Vec<StreamInfo>,
}

impl ProbeInfo {
    pub fn main_video(&self) -> Option<&StreamInfo> {
        self.streams
            .iter()
            .find(|s| s.kind == StreamKind::Video && !s.attached_pic)
    }
    pub fn audio(&self) -> impl Iterator<Item = &StreamInfo> {
        self.streams.iter().filter(|s| s.kind == StreamKind::Audio)
    }
}

pub fn parse_probe(json: &str) -> Option<ProbeInfo> {
    let v: Value = serde_json::from_str(json).ok()?;
    let fmt = v.get("format");
    let duration = fmt
        .and_then(|f| f.get("duration"))
        .and_then(|d| {
            d.as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or_else(|| d.as_f64())
        })
        .filter(|d| d.is_finite() && *d > 0.0);
    let format_name = fmt
        .and_then(|f| f.get("format_name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let streams = v
        .get("streams")?
        .as_array()?
        .iter()
        .filter_map(|s| {
            let kind = match s.get("codec_type")?.as_str()? {
                "video" => StreamKind::Video,
                "audio" => StreamKind::Audio,
                "subtitle" => StreamKind::Subtitle,
                _ => StreamKind::Other,
            };
            Some(StreamInfo {
                index: s.get("index")?.as_u64()? as u32,
                kind,
                codec: s
                    .get("codec_name")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string(),
                width: s.get("width").and_then(Value::as_u64).map(|x| x as u32),
                height: s.get("height").and_then(Value::as_u64).map(|x| x as u32),
                attached_pic: s
                    .get("disposition")
                    .and_then(|d| d.get("attached_pic"))
                    .and_then(Value::as_u64)
                    == Some(1),
                language: s
                    .get("tags")
                    .and_then(|t| t.get("language"))
                    .and_then(Value::as_str)
                    .map(String::from),
                bit_rate: s
                    .get("bit_rate")
                    .and_then(Value::as_str)
                    .and_then(|b| b.parse().ok()),
            })
        })
        .collect();
    Some(ProbeInfo {
        duration,
        format_name,
        streams,
    })
}

/// ISO 639-1 → ISO 639-2/B, which MP4/MOV require for subtitle language tags.
pub fn iso639_2(lang: &str) -> &'static str {
    let base = lang.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    match base.as_str() {
        "en" => "eng",
        "de" => "ger",
        "fr" => "fre",
        "es" => "spa",
        "it" => "ita",
        "pt" => "por",
        "ru" => "rus",
        "ja" => "jpn",
        "ko" => "kor",
        "zh" => "chi",
        "pl" => "pol",
        "nl" => "dut",
        "sv" => "swe",
        "no" | "nb" | "nn" => "nor",
        "da" => "dan",
        "fi" => "fin",
        "tr" => "tur",
        "ar" => "ara",
        "hi" => "hin",
        "cs" => "cze",
        "sk" => "slo",
        "uk" => "ukr",
        "el" => "gre",
        "he" | "iw" => "heb",
        "hu" => "hun",
        "ro" => "rum",
        "id" => "ind",
        "vi" => "vie",
        "th" => "tha",
        "bg" => "bul",
        "hr" => "hrv",
        "sr" => "srp",
        "lt" => "lit",
        "lv" => "lav",
        "et" => "est",
        "fa" => "per",
        "ms" => "may",
        "ca" => "cat",
        _ => "und",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubInput {
    pub path: PathBuf,
    pub lang: String,
}

/// What a conversion should produce.
#[derive(Debug, Clone, PartialEq)]
pub enum ConvertJob {
    Video {
        container: Container,
        video_only: bool,
        subs: Vec<SubInput>,
        cover: Option<PathBuf>,
    },
    Audio {
        format: AudioFormat,
        bitrate_kbps: Option<u32>,
        cover: Option<PathBuf>,
    },
}

/// Encoder names available in this FFmpeg build.
pub type Encoders = HashSet<String>;

fn s(x: &str) -> String {
    x.to_string()
}

/// Builds FFmpeg arguments. Returns the args, the extension of the output, and
/// the quality impact actually incurred.
pub fn build_args(
    input: &Path,
    probe: &ProbeInfo,
    job: &ConvertJob,
    encoders: &Encoders,
    output: &Path,
) -> Result<(Vec<String>, QualityImpact), Failure> {
    let mut a: Vec<String> = vec![
        s("-hide_banner"),
        s("-nostdin"),
        s("-y"),
        s("-loglevel"),
        s("error"),
        s("-i"),
        input.display().to_string(),
    ];
    let need = |name: &str| -> Result<String, Failure> {
        if encoders.is_empty() || encoders.contains(name) {
            Ok(name.to_string())
        } else {
            Err(Failure::new(
                ErrorKind::ConversionFailed,
                format!("this FFmpeg build has no {name} encoder"),
            ))
        }
    };
    let mut impact = QualityImpact::Lossless;
    match job {
        ConvertJob::Video {
            container,
            video_only,
            subs,
            cover,
        } => {
            let v = probe
                .main_video()
                .ok_or_else(|| Failure::new(ErrorKind::Validation, "the file contains no video stream"))?;
            let sub_codec = container.subtitle_codec();
            let subs: Vec<&SubInput> = if sub_codec.is_some() {
                subs.iter().collect()
            } else {
                Vec::new()
            };
            for sub in &subs {
                a.extend([s("-i"), sub.path.display().to_string()]);
            }
            let cover_input = match (cover, container) {
                (Some(c), Container::Mp4 | Container::Mov) => {
                    a.extend([s("-i"), c.display().to_string()]);
                    Some(1 + subs.len())
                }
                _ => None,
            };
            a.extend([s("-map"), format!("0:{}", v.index)]);
            let has_audio = probe.audio().next().is_some();
            if !video_only && has_audio {
                a.extend([s("-map"), s("0:a")]);
            }
            for (k, _) in subs.iter().enumerate() {
                a.extend([s("-map"), format!("{}:0", k + 1)]);
            }
            if let Some(ci) = cover_input {
                a.extend([s("-map"), format!("{ci}:0")]);
            }
            a.extend([s("-map_metadata"), s("0")]);

            // Video stream
            let vc = VideoCodec::from_name(&v.codec);
            if vc != VideoCodec::Other && container.accepts_video(vc) {
                a.extend([s("-c:v:0"), s("copy")]);
            } else {
                impact = QualityImpact::Reencode;
                match container {
                    Container::Webm => a.extend([
                        s("-c:v:0"),
                        need("libvpx-vp9")?,
                        s("-crf"),
                        s("32"),
                        s("-b:v:0"),
                        s("0"),
                        s("-row-mt"),
                        s("1"),
                        s("-deadline"),
                        s("good"),
                        s("-cpu-used"),
                        s("4"),
                    ]),
                    Container::Avi => a.extend([
                        s("-c:v:0"),
                        need("mpeg4")?,
                        s("-q:v"),
                        s("3"),
                        s("-tag:v"),
                        s("XVID"),
                    ]),
                    _ => a.extend([
                        s("-c:v:0"),
                        need("libx264")?,
                        s("-preset"),
                        s("medium"),
                        s("-crf"),
                        s("20"),
                        s("-pix_fmt"),
                        s("yuv420p"),
                    ]),
                }
            }
            // Audio streams
            if !video_only && has_audio {
                let all_fit = probe.audio().all(|st| {
                    let c = AudioCodec::from_name(&st.codec);
                    c != AudioCodec::Other && container.accepts_audio(c)
                });
                if all_fit {
                    a.extend([s("-c:a"), s("copy")]);
                } else {
                    impact = QualityImpact::Reencode;
                    match container {
                        Container::Webm => a.extend([s("-c:a"), need("libopus")?, s("-b:a"), s("160k")]),
                        Container::Avi => a.extend([s("-c:a"), need("libmp3lame")?, s("-b:a"), s("192k")]),
                        _ => a.extend([s("-c:a"), s("aac"), s("-b:a"), s("192k")]),
                    }
                }
            }
            if let Some(codec) = sub_codec
                && !subs.is_empty()
            {
                a.extend([s("-c:s"), s(codec)]);
                for (k, sub) in subs.iter().enumerate() {
                    a.extend([
                        format!("-metadata:s:s:{k}"),
                        format!("language={}", iso639_2(&sub.lang)),
                    ]);
                }
            }
            if cover_input.is_some() {
                a.extend([s("-c:v:1"), s("copy"), s("-disposition:v:1"), s("attached_pic")]);
            }
            if let (Some(c), Container::Mkv) = (cover, container) {
                a.extend([
                    s("-attach"),
                    c.display().to_string(),
                    s("-metadata:s:t:0"),
                    s("mimetype=image/jpeg"),
                    s("-metadata:s:t:0"),
                    s("filename=cover.jpg"),
                ]);
            }
            if matches!(container, Container::Mp4 | Container::Mov) {
                a.extend([s("-movflags"), s("+faststart")]);
            }
        }
        ConvertJob::Audio {
            format,
            bitrate_kbps,
            cover,
        } => {
            let st = probe
                .audio()
                .next()
                .ok_or_else(|| Failure::new(ErrorKind::Validation, "the file contains no audio stream"))?;
            let src = AudioCodec::from_name(&st.codec);
            let use_cover = cover.as_ref().filter(|_| format.supports_cover());
            if let Some(c) = use_cover {
                a.extend([s("-i"), c.display().to_string()]);
            }
            a.extend([s("-map"), format!("0:{}", st.index)]);
            if use_cover.is_some() {
                a.extend([s("-map"), s("1:0")]);
            }
            a.extend([s("-map_metadata"), s("0")]);
            let target = format.codec();
            let copy = match (format, target) {
                (AudioFormat::Original, _) => true,
                (_, Some(t)) => {
                    t == src && bitrate_kbps.is_none_or(|k| st.bit_rate.is_some_and(|b| b <= k as u64 * 1100))
                }
                _ => false,
            };
            if copy {
                a.extend([s("-c:a"), s("copy")]);
            } else {
                impact = if format.is_lossless() {
                    if src.is_lossless() {
                        QualityImpact::Lossless
                    } else {
                        QualityImpact::LosslessFromLossy
                    }
                } else {
                    QualityImpact::Reencode
                };
                let kbps = |default: u32| format!("{}k", bitrate_kbps.unwrap_or(default));
                match format {
                    AudioFormat::Mp3 => match bitrate_kbps {
                        Some(k) => a.extend([s("-c:a"), need("libmp3lame")?, s("-b:a"), format!("{k}k")]),
                        None => a.extend([s("-c:a"), need("libmp3lame")?, s("-q:a"), s("0")]),
                    },
                    AudioFormat::M4a | AudioFormat::Aac => {
                        a.extend([s("-c:a"), s("aac"), s("-b:a"), kbps(256)])
                    }
                    AudioFormat::Opus => a.extend([s("-c:a"), need("libopus")?, s("-b:a"), kbps(160)]),
                    AudioFormat::Flac => a.extend([s("-c:a"), s("flac")]),
                    AudioFormat::Wav => a.extend([s("-c:a"), s("pcm_s16le")]),
                    AudioFormat::Original => unreachable!("Original always copies"),
                }
            }
            if use_cover.is_some() {
                a.extend([
                    s("-c:v"),
                    s("copy"),
                    s("-disposition:v:0"),
                    s("attached_pic"),
                    s("-metadata:s:v"),
                    s("title=Album cover"),
                    s("-metadata:s:v"),
                    s("comment=Cover (front)"),
                ]);
            } else {
                a.push(s("-vn"));
            }
            if *format == AudioFormat::Mp3 {
                a.extend([s("-id3v2_version"), s("3"), s("-write_id3v1"), s("1")]);
            }
            if matches!(format, AudioFormat::M4a) {
                a.extend([s("-movflags"), s("+faststart")]);
            }
        }
    }
    a.extend([
        s("-progress"),
        s("pipe:1"),
        s("-nostats"),
        output.display().to_string(),
    ]);
    Ok((a, impact))
}

/// Output extension for a conversion job given the probed input.
pub fn output_ext(job: &ConvertJob, probe: &ProbeInfo) -> String {
    match job {
        ConvertJob::Video { container, .. } => container.ext().to_string(),
        ConvertJob::Audio {
            format: AudioFormat::Original,
            ..
        } => {
            let codec = probe.audio().next().map(|s| AudioCodec::from_name(&s.codec));
            original_audio_ext(codec, "")
        }
        ConvertJob::Audio { format, .. } => format.ext().unwrap_or("m4a").to_string(),
    }
}

/// Parses `-progress` output (`out_time_us=…`), returning seconds.
pub fn parse_progress_time(line: &str) -> Option<f64> {
    let (k, v) = line.trim().split_once('=')?;
    match k {
        "out_time_us" | "out_time_ms" => v
            .parse::<i64>()
            .ok()
            .filter(|x| *x >= 0)
            .map(|x| x as f64 / 1_000_000.0),
        _ => None,
    }
}

#[derive(Clone)]
pub struct Ffmpeg {
    pub ffmpeg: PathBuf,
    pub ffprobe: Option<PathBuf>,
    encoders: std::sync::Arc<tokio::sync::OnceCell<Encoders>>,
}

impl Ffmpeg {
    pub fn new(ffmpeg: PathBuf, ffprobe: Option<PathBuf>) -> Self {
        Self {
            ffmpeg,
            ffprobe,
            encoders: Default::default(),
        }
    }

    pub async fn encoders(&self) -> &Encoders {
        self.encoders
            .get_or_init(|| async {
                let cmd = process::command(&self.ffmpeg, ["-hide_banner", "-encoders"]);
                match process::run_capture(cmd, Duration::from_secs(20)).await {
                    Ok(out) => out
                        .stdout
                        .lines()
                        .filter_map(|l| {
                            let mut it = l.split_whitespace();
                            let flags = it.next()?;
                            let name = it.next()?;
                            (flags.len() == 6 && !flags.contains('=')).then(|| name.to_string())
                        })
                        .collect(),
                    Err(e) => {
                        tracing::warn!("could not list FFmpeg encoders: {e}");
                        Encoders::new()
                    }
                }
            })
            .await
    }

    pub async fn probe(&self, path: &Path) -> Result<ProbeInfo, Failure> {
        let ffprobe = self
            .ffprobe
            .as_ref()
            .ok_or_else(|| Failure::new(ErrorKind::MissingFfmpeg, "ffprobe not found"))?;
        let cmd = process::command(
            ffprobe,
            [
                "-v".as_ref(),
                "error".as_ref(),
                "-print_format".as_ref(),
                "json".as_ref(),
                "-show_format".as_ref(),
                "-show_streams".as_ref(),
                path.as_os_str(),
            ],
        );
        let out = process::run_capture(cmd, Duration::from_secs(60))
            .await
            .map_err(|e| Failure::new(ErrorKind::Validation, format!("ffprobe failed: {e}")))?;
        if !out.status.success() {
            return Err(Failure::new(
                ErrorKind::Validation,
                format!("ffprobe: {}", out.stderr.trim()),
            ));
        }
        parse_probe(&out.stdout)
            .ok_or_else(|| Failure::new(ErrorKind::Validation, "ffprobe returned unreadable data"))
    }

    /// Runs FFmpeg with `-progress pipe:1`, reporting fraction 0..=1.
    pub async fn run(
        &self,
        args: &[String],
        duration: Option<f64>,
        cancel: &CancellationToken,
        mut on_progress: impl FnMut(f32),
    ) -> Result<(), Failure> {
        let cmd = process::command(&self.ffmpeg, args);
        let mut mc =
            ManagedChild::spawn(cmd).map_err(|e| Failure::new(ErrorKind::MissingFfmpeg, e.to_string()))?;
        let stdout = mc
            .child
            .stdout
            .take()
            .ok_or_else(|| Failure::new(ErrorKind::ConversionFailed, "no stdout"))?;
        let stderr = mc
            .child
            .stderr
            .take()
            .ok_or_else(|| Failure::new(ErrorKind::ConversionFailed, "no stderr"))?;
        let err_task = tokio::spawn(async move {
            let mut lines = tokio::io::BufReader::new(stderr).lines();
            let mut buf = String::new();
            while let Ok(Some(l)) = lines.next_line().await {
                if buf.len() < 16 * 1024 {
                    buf.push_str(&l);
                    buf.push('\n');
                }
            }
            buf
        });
        let mut lines = tokio::io::BufReader::new(stdout).lines();
        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    mc.kill_tree().await;
                    return Err(Failure::new(ErrorKind::Cancelled, "conversion cancelled"));
                }
                line = lines.next_line() => match line {
                    Ok(Some(l)) => {
                        if let (Some(t), Some(d)) = (parse_progress_time(&l), duration.filter(|d| *d > 0.0)) {
                            on_progress((t / d).clamp(0.0, 1.0) as f32);
                        }
                    }
                    _ => break,
                }
            }
        }
        let status = tokio::select! {
            _ = cancel.cancelled() => {
                mc.kill_tree().await;
                return Err(Failure::new(ErrorKind::Cancelled, "conversion cancelled"));
            }
            st = mc.child.wait() => st.map_err(|e| Failure::new(ErrorKind::ConversionFailed, e.to_string()))?,
        };
        let stderr = err_task.await.unwrap_or_default();
        if status.success() {
            on_progress(1.0);
            Ok(())
        } else {
            let low = stderr.to_ascii_lowercase();
            let kind = if low.contains("no space left") || low.contains("disk full") {
                ErrorKind::DiskFull
            } else if low.contains("permission denied") {
                ErrorKind::PermissionDenied
            } else {
                ErrorKind::ConversionFailed
            };
            Err(Failure::new(
                kind,
                format!("ffmpeg exited with {status}: {}", stderr.trim()),
            ))
        }
    }

    /// Checks that a finished file is readable media of the expected shape.
    pub async fn validate(
        &self,
        path: &Path,
        expect_video: bool,
        expect_audio: bool,
        expected_duration: Option<f64>,
    ) -> Result<ProbeInfo, Failure> {
        let p = self.probe(path).await?;
        check_probe(&p, expect_video, expect_audio, expected_duration)?;
        Ok(p)
    }
}

pub fn check_probe(
    p: &ProbeInfo,
    expect_video: bool,
    expect_audio: bool,
    expected_duration: Option<f64>,
) -> Result<(), Failure> {
    if expect_video && p.main_video().is_none() {
        return Err(Failure::new(
            ErrorKind::Validation,
            "no video stream in the finished file",
        ));
    }
    if expect_audio && p.audio().next().is_none() {
        return Err(Failure::new(
            ErrorKind::Validation,
            "no audio stream in the finished file",
        ));
    }
    if let (Some(exp), Some(got)) = (expected_duration, p.duration)
        && exp > 10.0
        && got < exp * 0.5
    {
        return Err(Failure::new(
            ErrorKind::Validation,
            format!("file is shorter than expected ({got:.0}s of {exp:.0}s) — likely incomplete"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(json: &str) -> ProbeInfo {
        parse_probe(json).expect("probe json")
    }

    const MKV_VP9_OPUS: &str = r#"{"streams":[
        {"index":0,"codec_name":"vp9","codec_type":"video","width":1920,"height":1080,"disposition":{"attached_pic":0}},
        {"index":1,"codec_name":"opus","codec_type":"audio","tags":{"language":"eng"},"disposition":{"attached_pic":0}}],
        "format":{"format_name":"matroska,webm","duration":"635.000000"}}"#;
    const MP4_H264_AAC: &str = r#"{"streams":[
        {"index":0,"codec_name":"h264","codec_type":"video","width":1280,"height":720,"disposition":{"attached_pic":0}},
        {"index":1,"codec_name":"aac","codec_type":"audio","bit_rate":"129000","disposition":{"attached_pic":0}},
        {"index":2,"codec_name":"mjpeg","codec_type":"video","disposition":{"attached_pic":1}}],
        "format":{"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"10.5"}}"#;

    fn all() -> Encoders {
        Encoders::new()
    }

    fn has(args: &[String], seq: &[&str]) -> bool {
        args.windows(seq.len())
            .any(|w| w.iter().zip(seq).all(|(a, b)| a == b))
    }

    #[test]
    fn parses_probe_json() {
        let p = probe(MP4_H264_AAC);
        assert_eq!(p.duration, Some(10.5));
        assert_eq!(p.main_video().map(|v| v.index), Some(0));
        assert_eq!(p.streams.iter().filter(|s| s.attached_pic).count(), 1);
        assert_eq!(p.audio().next().and_then(|a| a.bit_rate), Some(129_000));
        assert!(parse_probe("garbage").is_none());
    }

    #[test]
    fn mkv_to_mp4_copies_compatible_streams() {
        let job = ConvertJob::Video {
            container: Container::Mp4,
            video_only: false,
            subs: vec![],
            cover: None,
        };
        let (a, impact) = build_args(
            Path::new("in.mkv"),
            &probe(MKV_VP9_OPUS),
            &job,
            &all(),
            Path::new("out.mp4"),
        )
        .expect("args");
        assert_eq!(impact, QualityImpact::Lossless);
        assert!(has(&a, &["-c:v:0", "copy"]));
        assert!(has(&a, &["-c:a", "copy"]));
        assert!(has(&a, &["-movflags", "+faststart"]));
        assert_eq!(a.last().map(String::as_str), Some("out.mp4"));
    }

    #[test]
    fn vp9_to_mov_reencodes() {
        let job = ConvertJob::Video {
            container: Container::Mov,
            video_only: false,
            subs: vec![],
            cover: None,
        };
        let (a, impact) = build_args(
            Path::new("in.mkv"),
            &probe(MKV_VP9_OPUS),
            &job,
            &all(),
            Path::new("out.mov"),
        )
        .expect("args");
        assert_eq!(impact, QualityImpact::Reencode);
        assert!(has(&a, &["-c:v:0", "libx264"]));
        assert!(has(&a, &["-c:a", "aac"])); // opus not allowed in MOV
    }

    #[test]
    fn missing_encoder_is_reported() {
        let job = ConvertJob::Video {
            container: Container::Mov,
            video_only: false,
            subs: vec![],
            cover: None,
        };
        let enc: Encoders = ["aac".to_string()].into_iter().collect();
        let e = build_args(
            Path::new("in.mkv"),
            &probe(MKV_VP9_OPUS),
            &job,
            &enc,
            Path::new("o.mov"),
        )
        .expect_err("no x264");
        assert_eq!(e.kind, ErrorKind::ConversionFailed);
    }

    #[test]
    fn subtitles_are_embedded_with_iso_tags() {
        let subs = vec![
            SubInput {
                path: "media.en.srt".into(),
                lang: "en".into(),
            },
            SubInput {
                path: "media.de.srt".into(),
                lang: "de-DE".into(),
            },
        ];
        let job = ConvertJob::Video {
            container: Container::Mp4,
            video_only: false,
            subs,
            cover: Some("media.jpg".into()),
        };
        let (a, _) = build_args(
            Path::new("in.mp4"),
            &probe(MP4_H264_AAC),
            &job,
            &all(),
            Path::new("out.mp4"),
        )
        .expect("args");
        assert!(has(&a, &["-map", "1:0"]) && has(&a, &["-map", "2:0"]) && has(&a, &["-map", "3:0"]));
        assert!(has(&a, &["-c:s", "mov_text"]));
        assert!(has(&a, &["-metadata:s:s:1", "language=ger"]));
        assert!(has(&a, &["-disposition:v:1", "attached_pic"]));
        // only the main video stream from the input, not its embedded cover
        assert!(has(&a, &["-map", "0:0"]) && !has(&a, &["-map", "0:2"]));
    }

    #[test]
    fn avi_cannot_hold_subtitles() {
        let subs = vec![SubInput {
            path: "media.en.srt".into(),
            lang: "en".into(),
        }];
        let job = ConvertJob::Video {
            container: Container::Avi,
            video_only: false,
            subs,
            cover: None,
        };
        let (a, _) = build_args(
            Path::new("in.mp4"),
            &probe(MP4_H264_AAC),
            &job,
            &all(),
            Path::new("o.avi"),
        )
        .expect("args");
        assert!(!a.iter().any(|x| x == "-c:s"));
        assert!(has(&a, &["-c:v:0", "mpeg4"]));
    }

    #[test]
    fn video_only_drops_audio() {
        let job = ConvertJob::Video {
            container: Container::Mp4,
            video_only: true,
            subs: vec![],
            cover: None,
        };
        let (a, _) = build_args(
            Path::new("in.mkv"),
            &probe(MKV_VP9_OPUS),
            &job,
            &all(),
            Path::new("o.mp4"),
        )
        .expect("args");
        assert!(!has(&a, &["-map", "0:a"]));
    }

    #[test]
    fn audio_conversions() {
        let p = probe(MP4_H264_AAC);
        let mp3 = ConvertJob::Audio {
            format: AudioFormat::Mp3,
            bitrate_kbps: Some(192),
            cover: Some("c.jpg".into()),
        };
        let (a, impact) =
            build_args(Path::new("in.m4a"), &p, &mp3, &all(), Path::new("o.mp3")).expect("args");
        assert_eq!(impact, QualityImpact::Reencode);
        assert!(has(&a, &["-c:a", "libmp3lame", "-b:a", "192k"]));
        assert!(has(&a, &["-disposition:v:0", "attached_pic"]));
        assert!(has(&a, &["-id3v2_version", "3"]));

        // AAC → M4A without a bitrate request: stream copy
        let m4a = ConvertJob::Audio {
            format: AudioFormat::M4a,
            bitrate_kbps: None,
            cover: None,
        };
        let (a, impact) =
            build_args(Path::new("in.mp4"), &p, &m4a, &all(), Path::new("o.m4a")).expect("args");
        assert_eq!(impact, QualityImpact::Lossless);
        assert!(has(&a, &["-c:a", "copy"]) && a.contains(&"-vn".to_string()));

        // Opus has no cover support → cover ignored, -vn used
        let opus = ConvertJob::Audio {
            format: AudioFormat::Opus,
            bitrate_kbps: Some(128),
            cover: Some("c.jpg".into()),
        };
        let (a, _) = build_args(Path::new("in.mp4"), &p, &opus, &all(), Path::new("o.opus")).expect("args");
        assert!(!a.contains(&"c.jpg".to_string()) && a.contains(&"-vn".to_string()));

        let flac = ConvertJob::Audio {
            format: AudioFormat::Flac,
            bitrate_kbps: None,
            cover: None,
        };
        let (_, impact) =
            build_args(Path::new("in.mp4"), &p, &flac, &all(), Path::new("o.flac")).expect("args");
        assert_eq!(impact, QualityImpact::LosslessFromLossy);

        let orig = ConvertJob::Audio {
            format: AudioFormat::Original,
            bitrate_kbps: None,
            cover: None,
        };
        assert_eq!(output_ext(&orig, &probe(MKV_VP9_OPUS)), "opus");
    }

    #[test]
    fn progress_and_languages() {
        assert_eq!(parse_progress_time("out_time_us=1500000"), Some(1.5));
        assert_eq!(parse_progress_time("out_time_us=N/A"), None);
        assert_eq!(parse_progress_time("progress=continue"), None);
        assert_eq!(iso639_2("pt-BR"), "por");
        assert_eq!(iso639_2("xx"), "und");
    }

    #[test]
    fn validation_rules() {
        let p = probe(MP4_H264_AAC);
        assert!(check_probe(&p, true, true, Some(10.0)).is_ok());
        assert!(check_probe(&p, true, true, Some(600.0)).is_err());
        let audio_only = probe(
            r#"{"streams":[{"index":0,"codec_name":"mp3","codec_type":"audio"}],"format":{"duration":"3"}}"#,
        );
        assert!(check_probe(&audio_only, true, false, None).is_err());
        assert!(check_probe(&audio_only, false, true, None).is_ok());
    }
}
