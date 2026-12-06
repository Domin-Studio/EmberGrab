#![allow(clippy::unwrap_used)] // integration tests
//! Real FFmpeg conversions on synthetic media (skipped when FFmpeg is absent).

mod common;

use embergrab_core::media::{AudioFormat, Container};
use embergrab_core::planner::QualityImpact;
use embergrab_engine::ffmpeg::{self, ConvertJob, Ffmpeg, SubInput};
use tokio_util::sync::CancellationToken;

fn ff() -> Option<Ffmpeg> {
    let Some((f, p)) = common::ffmpeg_bins() else {
        eprintln!("FFmpeg not found — skipping conversion tests");
        return None;
    };
    Some(Ffmpeg::new(f, Some(p)))
}

async fn convert(
    ff: &Ffmpeg,
    input: &std::path::Path,
    job: &ConvertJob,
    out: &std::path::Path,
) -> QualityImpact {
    let probe = ff.probe(input).await.expect("probe input");
    let (args, impact) = ffmpeg::build_args(input, &probe, job, ff.encoders().await, out).expect("args");
    let mut last = 0.0;
    ff.run(&args, probe.duration, &CancellationToken::new(), |f| last = f)
        .await
        .expect("ffmpeg run");
    assert_eq!(last, 1.0);
    impact
}

#[tokio::test]
async fn remux_mkv_to_mp4_is_lossless_copy() {
    let Some(ff) = ff() else { return };
    let d = tempfile::tempdir().expect("tmp");
    let src = d.path().join("src.mkv");
    common::make_clip(&ff.ffmpeg, &src, "libx264", "aac");
    let out = d.path().join("out.mp4");
    let job = ConvertJob::Video {
        container: Container::Mp4,
        video_only: false,
        subs: vec![],
        cover: None,
    };
    assert_eq!(convert(&ff, &src, &job, &out).await, QualityImpact::Lossless);
    let p = ff
        .validate(&out, true, true, Some(3.0))
        .await
        .expect("valid output");
    assert_eq!(p.main_video().map(|v| v.codec.as_str()), Some("h264"));
}

#[tokio::test]
async fn vp9_to_mov_reencodes_to_h264() {
    let Some(ff) = ff() else { return };
    let d = tempfile::tempdir().expect("tmp");
    let src = d.path().join("src.webm");
    common::make_clip(&ff.ffmpeg, &src, "libvpx-vp9", "libopus");
    let out = d.path().join("out.mov");
    let job = ConvertJob::Video {
        container: Container::Mov,
        video_only: false,
        subs: vec![],
        cover: None,
    };
    assert_eq!(convert(&ff, &src, &job, &out).await, QualityImpact::Reencode);
    let p = ff.validate(&out, true, true, Some(3.0)).await.expect("valid");
    assert_eq!(p.main_video().map(|v| v.codec.as_str()), Some("h264"));
    assert_eq!(p.audio().next().map(|a| a.codec.as_str()), Some("aac"));
}

#[tokio::test]
async fn audio_extraction_formats() {
    let Some(ff) = ff() else { return };
    let d = tempfile::tempdir().expect("tmp");
    let src = d.path().join("src.mp4");
    common::make_clip(&ff.ffmpeg, &src, "libx264", "aac");
    // cover art for formats that support it
    let cover = d.path().join("cover.jpg");
    let st = std::process::Command::new(&ff.ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=orange:s=64x64:d=1",
            "-frames:v",
            "1",
        ])
        .arg(&cover)
        .status()
        .expect("cover");
    assert!(st.success());
    for (fmt, codec, with_cover) in [
        (AudioFormat::Mp3, "mp3", true),
        (AudioFormat::M4a, "aac", true),
        (AudioFormat::Opus, "opus", false),
        (AudioFormat::Flac, "flac", true),
        (AudioFormat::Wav, "pcm_s16le", false),
    ] {
        let job = ConvertJob::Audio {
            format: fmt,
            bitrate_kbps: Some(128),
            cover: Some(cover.clone()),
        };
        let probe = ff.probe(&src).await.expect("probe");
        let out = d.path().join(format!("out.{}", ffmpeg::output_ext(&job, &probe)));
        convert(&ff, &src, &job, &out).await;
        let p = ff
            .validate(&out, false, true, Some(3.0))
            .await
            .expect("valid audio");
        assert_eq!(p.audio().next().map(|a| a.codec.as_str()), Some(codec), "{fmt:?}");
        assert_eq!(
            p.streams.iter().any(|s| s.attached_pic),
            with_cover,
            "cover for {fmt:?}"
        );
    }
}

#[tokio::test]
async fn subtitles_are_embedded() {
    let Some(ff) = ff() else { return };
    let d = tempfile::tempdir().expect("tmp");
    let src = d.path().join("src.mp4");
    common::make_clip(&ff.ffmpeg, &src, "libx264", "aac");
    let srt = d.path().join("media.en.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:02,000\nHello from EmberGrab\n").expect("srt");
    let out = d.path().join("out.mkv");
    let job = ConvertJob::Video {
        container: Container::Mkv,
        video_only: false,
        subs: vec![SubInput {
            path: srt,
            lang: "en".into(),
        }],
        cover: None,
    };
    convert(&ff, &src, &job, &out).await;
    let p = ff.probe(&out).await.expect("probe");
    let sub = p
        .streams
        .iter()
        .find(|s| s.kind == ffmpeg::StreamKind::Subtitle)
        .expect("subtitle stream");
    assert_eq!(sub.language.as_deref(), Some("eng"));
}

#[tokio::test]
async fn cancellation_stops_ffmpeg() {
    let Some(ff) = ff() else { return };
    let d = tempfile::tempdir().expect("tmp");
    let out = d.path().join("long.mp4");
    let args: Vec<String> = [
        "-hide_banner",
        "-nostdin",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1280x720:rate=30:duration=600",
        "-c:v",
        "libx264",
        "-preset",
        "veryslow",
        "-progress",
        "pipe:1",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([out.display().to_string()])
    .collect();
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        c2.cancel();
    });
    let start = std::time::Instant::now();
    let r = ff.run(&args, Some(600.0), &cancel, |_| {}).await;
    assert_eq!(
        r.expect_err("cancelled").kind,
        embergrab_core::errors::ErrorKind::Cancelled
    );
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
}
