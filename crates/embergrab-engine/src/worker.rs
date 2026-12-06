//! Executes one job: download → post-process → validate → move into place.

use crate::ffmpeg::{self, ConvertJob, Ffmpeg, ProbeInfo, SubInput};
use crate::job::{JobId, JobKind, JobSpec, Phase, Progress};
use crate::native;
use crate::net::RateLimiter;
use crate::paths::{self, TEMP_DIR_NAME};
use crate::tools::ToolPaths;
use crate::ytdlp_run::{self, YtEvent};
use embergrab_core::errors::{ErrorKind, Failure, classify_io};
use embergrab_core::filename::{sanitize_ext, sanitize_stem, unique_path};
use embergrab_core::media::{AudioCodec, AudioFormat, Backend, Container, VideoCodec};
use embergrab_core::planner::{Conversion, OutputKind, Selection, original_audio_ext};
use embergrab_core::url_policy::{self, UrlPolicy};
use embergrab_core::ytdlp::{DownloadArgs, EngineEnv, SubtitleArgs, TEMP_STEM};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// Everything a worker needs, cloned per job.
#[derive(Clone)]
pub struct WorkerCtx {
    pub client: reqwest::Client,
    pub tools: ToolPaths,
    pub ffmpeg: Option<Ffmpeg>,
    pub cache_dir: PathBuf,
    pub limiter: RateLimiter,
    /// Per-process limit for yt-dlp (bytes/s), derived from the global limit.
    pub ytdlp_rate: Option<u64>,
    pub policy: UrlPolicy,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Finished {
    pub output: PathBuf,
    pub extra_files: Vec<PathBuf>,
    pub size: u64,
    /// Informational notice for the user.
    pub notice: Option<String>,
}

const SUB_EXTS: &[&str] = &["srt", "vtt", "ass", "ssa", "lrc", "ttml", "srv3", "json3"];

fn io_fail(e: std::io::Error) -> Failure {
    Failure::new(classify_io(&e), e.to_string())
}

/// Throttles progress messages to the UI.
struct Throttle {
    last: Instant,
    last_phase: Option<Phase>,
}

impl Throttle {
    fn new() -> Self {
        Self {
            last: Instant::now() - Duration::from_secs(1),
            last_phase: None,
        }
    }
    fn ready(&mut self, p: &Progress) -> bool {
        if self.last_phase != Some(p.phase) || self.last.elapsed() >= Duration::from_millis(250) {
            self.last = Instant::now();
            self.last_phase = Some(p.phase);
            true
        } else {
            false
        }
    }
}

pub async fn run(
    ctx: &WorkerCtx,
    id: JobId,
    spec: &JobSpec,
    cancel: &CancellationToken,
    mut progress: impl FnMut(Progress),
) -> Result<Finished, Failure> {
    let temp = paths::job_temp_dir(&spec.output_dir, id);
    tokio::fs::create_dir_all(&temp).await.map_err(io_fail)?;
    if let Some(parent) = temp.parent() {
        paths::hide_dir(parent);
    }
    let mut throttle = Throttle::new();
    let mut emit = |p: Progress, force: bool| {
        if force || throttle.ready(&p) {
            progress(p);
        }
    };
    emit(
        Progress {
            phase: Phase::Starting,
            ..Progress::default()
        },
        true,
    );

    let mut notice = None;
    let (downloaded, job) = match &spec.kind {
        JobKind::Download {
            backend,
            selection,
            plan,
            duration,
            auto_sub_langs,
            subs_fallback_auto,
        } => {
            let file =
                match backend {
                    Backend::Native => {
                        let url = url::Url::parse(&spec.url)
                            .map_err(|e| Failure::new(ErrorKind::InvalidUrl, e.to_string()))?;
                        url_policy::check_url(&url, ctx.policy)
                            .map_err(|e| Failure::new(ErrorKind::InvalidUrl, e.to_string()))?;
                        let ext = embergrab_core::sources::path_extension(&url)
                            .and_then(|e| sanitize_ext(&e))
                            .unwrap_or_else(|| "bin".into());
                        let out =
                            native::download(&ctx.client, &url, &temp, &ext, &ctx.limiter, cancel, |np| {
                                let eta = match (np.total, np.speed) {
                                    (Some(t), s) if s > 0.0 => {
                                        Some(t.saturating_sub(np.downloaded) as f64 / s)
                                    }
                                    _ => None,
                                };
                                emit(
                                    Progress {
                                        phase: Phase::Downloading { part: 1, parts: 1 },
                                        downloaded: np.downloaded,
                                        total: np.total,
                                        speed: np.speed,
                                        eta,
                                        fraction: None,
                                    },
                                    false,
                                );
                            })
                            .await?;
                        if out.restarted {
                            notice = Some(ErrorKind::ResumeRejected.message().to_string());
                        }
                        out.path
                    }
                    Backend::YtDlp => {
                        let yt =
                            ctx.tools.yt_dlp.as_ref().ok_or_else(|| {
                                Failure::new(ErrorKind::MissingEngine, "yt-dlp not installed")
                            })?;
                        let env = EngineEnv {
                            ffmpeg_dir: ctx.tools.ffmpeg_dir(),
                            deno: ctx.tools.deno.as_deref(),
                            cache_dir: Some(&ctx.cache_dir),
                        };
                        let (manual, auto): (Vec<String>, Vec<String>) = if *subs_fallback_auto {
                            (
                                selection.subtitles.langs.clone(),
                                selection.subtitles.langs.clone(),
                            )
                        } else {
                            selection
                                .subtitles
                                .langs
                                .iter()
                                .cloned()
                                .partition(|l| !auto_sub_langs.contains(l))
                        };
                        let want_cover = selection.embed_thumbnail && cover_supported(selection);
                        let args = DownloadArgs {
                            url: &spec.url,
                            format_selector: &plan.format_selector,
                            merge_output_format: plan.merge_format.as_deref(),
                            temp_dir: &temp,
                            subtitles: SubtitleArgs {
                                manual_langs: manual,
                                auto_langs: auto,
                                convert_to: selection.subtitles.format.convert_arg().map(String::from),
                            },
                            write_thumbnail: want_cover,
                            embed_metadata: selection.embed_metadata,
                            rate_limit: ctx.ytdlp_rate,
                            concurrent_fragments: 3,
                        };
                        let parts = match (&plan.video, &plan.audio) {
                            (Some(_), Some(_)) => 2,
                            _ => 1,
                        };
                        let out =
                            ytdlp_run::download(yt, &env, &args, parts, plan.estimated_size, cancel, |ev| {
                                match ev {
                                    YtEvent::Progress(p) => emit(p, false),
                                    YtEvent::Phase(ph) => emit(
                                        Progress {
                                            phase: ph,
                                            ..Progress::default()
                                        },
                                        true,
                                    ),
                                }
                            })
                            .await?;
                        match out.file.filter(|f| f.is_file() && f.starts_with(&temp)) {
                            Some(f) => f,
                            None => find_media(&temp).await?,
                        }
                    }
                };
            let subs = if selection.subtitles.langs.is_empty() {
                Vec::new()
            } else {
                find_subs(&temp).await
            };
            let cover = Some(temp.join(format!("{TEMP_STEM}.jpg"))).filter(|p| p.is_file());
            let job = target_job(selection, &plan.conversion, subs, cover);
            ((file, *duration), job)
        }
        JobKind::Convert { input, target } => {
            let job = match target {
                crate::job::ConvertTarget::Video(c) => ConvertJob::Video {
                    container: *c,
                    video_only: false,
                    subs: vec![],
                    cover: None,
                },
                crate::job::ConvertTarget::Audio { format, bitrate_kbps } => ConvertJob::Audio {
                    format: *format,
                    bitrate_kbps: *bitrate_kbps,
                    cover: None,
                },
            };
            ((input.clone(), None), job)
        }
    };
    let (file, duration) = downloaded;

    // ---- post-process --------------------------------------------------------
    let ff = ctx.ffmpeg.as_ref();
    let probe = match (ff, ff.and_then(|f| f.ffprobe.as_ref())) {
        (Some(f), Some(_)) => Some(f.probe(&file).await?),
        _ => None,
    };
    let duration = duration.or(probe.as_ref().and_then(|p| p.duration));
    let src_ext = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_convert_job = matches!(spec.kind, JobKind::Convert { .. });
    let (final_file, ext) = match &probe {
        Some(p) if is_convert_job || needs_conversion(&job, p, &src_ext) => {
            let ff =
                ff.ok_or_else(|| Failure::new(ErrorKind::MissingFfmpeg, "FFmpeg is required to convert"))?;
            let ext = ffmpeg::output_ext(&job, p);
            let out = temp.join(format!("converted.{ext}"));
            let (args, _impact) = ffmpeg::build_args(&file, p, &job, ff.encoders().await, &out)?;
            emit(
                Progress {
                    phase: Phase::Converting,
                    fraction: Some(0.0),
                    ..Progress::default()
                },
                true,
            );
            ff.run(&args, duration, cancel, |f| {
                emit(
                    Progress {
                        phase: Phase::Converting,
                        fraction: Some(f),
                        ..Progress::default()
                    },
                    false,
                )
            })
            .await?;
            (out, ext)
        }
        Some(_) => (file.clone(), src_ext.clone()),
        None => {
            if is_convert_job || plan_requires_conversion(&spec.kind) {
                return Err(Failure::new(
                    ErrorKind::MissingFfmpeg,
                    "FFmpeg and FFprobe are required for this download",
                ));
            }
            (file.clone(), src_ext.clone())
        }
    };

    // ---- validate -------------------------------------------------------------
    emit(
        Progress {
            phase: Phase::Validating,
            ..Progress::default()
        },
        true,
    );
    if let Some(f) = ff.filter(|f| f.ffprobe.is_some()) {
        let (expect_video, expect_audio) = match &job {
            ConvertJob::Video { .. } => (true, false),
            ConvertJob::Audio { .. } => (false, true),
        };
        f.validate(&final_file, expect_video, expect_audio, duration)
            .await?;
    }
    let size = tokio::fs::metadata(&final_file).await.map_err(io_fail)?.len();
    if size == 0 {
        return Err(Failure::new(
            ErrorKind::Validation,
            "the downloaded file is empty",
        ));
    }

    // ---- move into place --------------------------------------------------------
    emit(
        Progress {
            phase: Phase::Finishing,
            ..Progress::default()
        },
        true,
    );
    let ext = sanitize_ext(&ext).unwrap_or_else(|| "bin".into());
    let mut stem = sanitize_stem(&spec.title, "download");
    if let (Some((_, idx)), true) = (&spec.playlist, spec.number_in_playlist) {
        stem = format!("{idx:02} - {stem}");
    }
    tokio::fs::create_dir_all(&spec.output_dir)
        .await
        .map_err(io_fail)?;
    let dest = unique_path(&spec.output_dir, &stem, &ext, |p| p.exists());
    let dest_stem = dest
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&stem)
        .to_string();
    move_file(&final_file, &dest).await?;

    let mut extra = Vec::new();
    if let JobKind::Download { selection, .. } = &spec.kind {
        let embedded = matches!(&job, ConvertJob::Video { subs, .. } if !subs.is_empty());
        if selection.subtitles.keep_files || !embedded {
            for sub in find_subs(&temp).await {
                let sub_ext = sub
                    .path
                    .extension()
                    .and_then(|e| e.to_str())
                    .and_then(sanitize_ext)
                    .unwrap_or_else(|| "srt".into());
                let lang = sanitize_stem(&sub.lang, "sub");
                let target = unique_path(&spec.output_dir, &format!("{dest_stem}.{lang}"), &sub_ext, |p| {
                    p.exists()
                });
                if move_file(&sub.path, &target).await.is_ok() {
                    extra.push(target);
                }
            }
        }
    }
    cleanup_temp(&temp).await;
    Ok(Finished {
        output: dest,
        extra_files: extra,
        size,
        notice,
    })
}

fn cover_supported(sel: &Selection) -> bool {
    match sel.kind {
        OutputKind::Audio => sel.audio_format.supports_cover(),
        _ => matches!(sel.container, Container::Mp4 | Container::Mov | Container::Mkv),
    }
}

fn plan_requires_conversion(kind: &JobKind) -> bool {
    matches!(kind, JobKind::Download { plan, .. } if plan.conversion != Conversion::None)
}

/// The conversion target for a finished download.
pub fn target_job(
    sel: &Selection,
    conversion: &Conversion,
    subs: Vec<SubInput>,
    cover: Option<PathBuf>,
) -> ConvertJob {
    match sel.kind {
        OutputKind::Audio => {
            let bitrate_kbps = match conversion {
                Conversion::Audio { bitrate_kbps, .. } => *bitrate_kbps,
                _ => None,
            };
            ConvertJob::Audio {
                format: sel.audio_format,
                bitrate_kbps,
                cover: cover.filter(|_| sel.embed_thumbnail),
            }
        }
        OutputKind::Video | OutputKind::VideoOnly => ConvertJob::Video {
            container: sel.container,
            video_only: sel.kind == OutputKind::VideoOnly,
            subs: if sel.subtitles.embed && sel.container.subtitle_codec().is_some() {
                subs
            } else {
                Vec::new()
            },
            cover: cover.filter(|_| {
                sel.embed_thumbnail
                    && matches!(sel.container, Container::Mp4 | Container::Mov | Container::Mkv)
            }),
        },
    }
}

/// Decides — from the real probed file — whether FFmpeg must run at all.
pub fn needs_conversion(job: &ConvertJob, p: &ProbeInfo, src_ext: &str) -> bool {
    match job {
        ConvertJob::Video {
            container,
            video_only,
            subs,
            cover,
        } => {
            if !subs.is_empty() || cover.is_some() || src_ext != container.ext() {
                return true;
            }
            let video_ok = p.main_video().is_some_and(|v| {
                let c = VideoCodec::from_name(&v.codec);
                c != VideoCodec::Other && container.accepts_video(c)
            });
            let audio_ok = p.audio().all(|a| {
                let c = AudioCodec::from_name(&a.codec);
                c != AudioCodec::Other && container.accepts_audio(c)
            });
            let extra_audio = *video_only && p.audio().next().is_some();
            !video_ok
                || !audio_ok
                || extra_audio
                || p.streams.iter().any(|s| s.attached_pic) && *container == Container::Webm
        }
        ConvertJob::Audio {
            format,
            bitrate_kbps,
            cover,
        } => {
            let has_video = p
                .streams
                .iter()
                .any(|s| s.kind == ffmpeg::StreamKind::Video && !s.attached_pic);
            if cover.is_some() || has_video {
                return true;
            }
            let codec = p.audio().next().map(|a| AudioCodec::from_name(&a.codec));
            match format {
                AudioFormat::Original => src_ext != original_audio_ext(codec, src_ext),
                f => !(codec == f.codec() && Some(src_ext) == f.ext() && bitrate_kbps.is_none()),
            }
        }
    }
}

async fn find_media(dir: &Path) -> Result<PathBuf, Failure> {
    let mut rd = tokio::fs::read_dir(dir).await.map_err(io_fail)?;
    let mut best: Option<(u64, PathBuf)> = None;
    while let Ok(Some(e)) = rd.next_entry().await {
        let p = e.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !name.starts_with(TEMP_STEM)
            || matches!(
                ext.as_str(),
                "part" | "ytdl" | "jpg" | "png" | "webp" | "json" | "temp"
            )
            || SUB_EXTS.contains(&ext.as_str())
            || name.contains(".part")
        {
            continue;
        }
        let size = e.metadata().await.map(|m| m.len()).unwrap_or(0);
        if best.as_ref().is_none_or(|(s, _)| size > *s) {
            best = Some((size, p));
        }
    }
    best.map(|(_, p)| p).ok_or_else(|| {
        Failure::new(
            ErrorKind::Validation,
            "the engine finished but no media file was produced",
        )
    })
}

/// Subtitle files written by yt-dlp: `media.<lang>.<ext>`.
async fn find_subs(dir: &Path) -> Vec<SubInput> {
    let mut out = Vec::new();
    let Ok(mut rd) = tokio::fs::read_dir(dir).await else {
        return out;
    };
    while let Ok(Some(e)) = rd.next_entry().await {
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(rest) = name.strip_prefix(&format!("{TEMP_STEM}.")) else {
            continue;
        };
        let Some((lang, ext)) = rest.rsplit_once('.') else {
            continue;
        };
        if SUB_EXTS.contains(&ext.to_ascii_lowercase().as_str()) && !lang.is_empty() && !lang.contains('.') {
            out.push(SubInput {
                path: p.clone(),
                lang: lang.to_string(),
            });
        }
    }
    out.sort_by(|a, b| a.lang.cmp(&b.lang));
    out
}

/// Rename, falling back to copy+delete across volumes. Never overwrites.
async fn move_file(from: &Path, to: &Path) -> Result<(), Failure> {
    if to.exists() {
        return Err(Failure::new(
            ErrorKind::Unknown,
            format!("refusing to overwrite {}", to.display()),
        ));
    }
    match tokio::fs::rename(from, to).await {
        Ok(()) => Ok(()),
        Err(_) => {
            tokio::fs::copy(from, to).await.map_err(io_fail)?;
            tokio::fs::remove_file(from).await.map_err(io_fail)?;
            Ok(())
        }
    }
}

/// Removes a job's temp dir, and the shared `.embergrab-tmp` if now empty.
pub async fn cleanup_temp(temp: &Path) {
    let _ = tokio::fs::remove_dir_all(temp).await;
    if let Some(parent) = temp
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == TEMP_DIR_NAME))
    {
        let _ = tokio::fs::remove_dir(parent).await; // only succeeds when empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg::parse_probe;

    fn p(json: &str) -> ProbeInfo {
        parse_probe(json).expect("probe")
    }
    const H264_AAC: &str = r#"{"streams":[{"index":0,"codec_name":"h264","codec_type":"video"},{"index":1,"codec_name":"aac","codec_type":"audio"}],"format":{"duration":"5"}}"#;
    const AAC_ONLY: &str = r#"{"streams":[{"index":0,"codec_name":"aac","codec_type":"audio","bit_rate":"128000"}],"format":{"duration":"5"}}"#;

    #[test]
    fn skips_conversion_when_already_final() {
        let v = ConvertJob::Video {
            container: Container::Mp4,
            video_only: false,
            subs: vec![],
            cover: None,
        };
        assert!(!needs_conversion(&v, &p(H264_AAC), "mp4"));
        assert!(needs_conversion(&v, &p(H264_AAC), "mkv"));
        let webm = ConvertJob::Video {
            container: Container::Webm,
            video_only: false,
            subs: vec![],
            cover: None,
        };
        assert!(needs_conversion(&webm, &p(H264_AAC), "webm"));
        let vo = ConvertJob::Video {
            container: Container::Mp4,
            video_only: true,
            subs: vec![],
            cover: None,
        };
        assert!(needs_conversion(&vo, &p(H264_AAC), "mp4"));

        let m4a = ConvertJob::Audio {
            format: AudioFormat::M4a,
            bitrate_kbps: None,
            cover: None,
        };
        assert!(!needs_conversion(&m4a, &p(AAC_ONLY), "m4a"));
        let mp3 = ConvertJob::Audio {
            format: AudioFormat::Mp3,
            bitrate_kbps: Some(192),
            cover: None,
        };
        assert!(needs_conversion(&mp3, &p(AAC_ONLY), "m4a"));
        let orig = ConvertJob::Audio {
            format: AudioFormat::Original,
            bitrate_kbps: None,
            cover: None,
        };
        assert!(!needs_conversion(&orig, &p(AAC_ONLY), "m4a"));
        assert!(needs_conversion(&orig, &p(H264_AAC), "mp4"));
    }

    #[tokio::test]
    async fn finds_media_and_subs_in_temp_dir() {
        let d = tempfile::tempdir().expect("tmp");
        for (name, size) in [
            ("media.mp4", 100usize),
            ("media.f137.mp4.part", 500),
            ("media.en.srt", 10),
            ("media.de-DE.vtt", 10),
            ("media.jpg", 50),
            ("resume.json", 5),
        ] {
            std::fs::write(d.path().join(name), vec![0u8; size]).expect("write");
        }
        assert_eq!(
            find_media(d.path()).await.expect("media"),
            d.path().join("media.mp4")
        );
        let subs = find_subs(d.path()).await;
        assert_eq!(
            subs.iter().map(|s| s.lang.as_str()).collect::<Vec<_>>(),
            vec!["de-DE", "en"]
        );
    }

    #[tokio::test]
    async fn move_never_overwrites() {
        let d = tempfile::tempdir().expect("tmp");
        let a = d.path().join("a");
        let b = d.path().join("b");
        std::fs::write(&a, b"new").expect("w");
        std::fs::write(&b, b"precious").expect("w");
        assert!(move_file(&a, &b).await.is_err());
        assert_eq!(std::fs::read(&b).expect("r"), b"precious");
    }
}
