#![allow(clippy::unwrap_used)] // integration tests
//! End-to-end: Engine → analyse a direct link → enqueue → download → finalise
//! → history; plus queue recovery after an unclean stop.

mod common;

use common::{ServerState, serve};
use embergrab_core::media::{Analysis, Container};
use embergrab_core::planner::{self, OutputKind, Selection, VideoQuality};
use embergrab_core::settings::Settings;
use embergrab_engine::analyze;
use embergrab_engine::job::JobState;
use embergrab_engine::paths::AppPaths;
use embergrab_engine::store::HistoryFilter;
use embergrab_engine::{Command, Engine, Event};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn setup(root: &std::path::Path) -> (AppPaths, Settings) {
    let paths = AppPaths::with_roots(&root.join("cfg"), &root.join("data"), &root.join("Downloads"));
    let settings = Settings {
        allow_local_network: true,
        ..Settings::default()
    };
    embergrab_engine::settings_file::save(&paths.settings_path, &settings).expect("settings");
    (paths, settings)
}

fn wait_for<T>(engine: &Engine, timeout: Duration, mut f: impl FnMut(Event) -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        while let Some(e) = engine.try_recv() {
            if let Some(v) = f(e) {
                return v;
            }
        }
        assert!(start.elapsed() < timeout, "timed out waiting for engine event");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn direct_link_end_to_end() {
    let Some((ffmpeg, _)) = common::ffmpeg_bins() else {
        eprintln!("FFmpeg not found — skipping");
        return;
    };
    let root = tempfile::tempdir().expect("tmp");
    // Synthetic clip served by the local test server.
    let clip = root.path().join("clip.mp4");
    common::make_clip(&ffmpeg, &clip, "libx264", "aac");
    let bytes = std::fs::read(&clip).expect("clip");
    let rt = tokio::runtime::Runtime::new().expect("rt");
    let base = rt.block_on(serve(ServerState::new(bytes.clone(), "video/mp4")));

    let (paths, _) = setup(root.path());
    let mut engine = Engine::start(paths.clone(), Arc::new(|| {})).expect("start");
    let settings = wait_for(&engine, Duration::from_secs(10), |e| match e {
        Event::Ready { settings, .. } => Some(*settings),
        _ => None,
    });
    assert!(settings.allow_local_network);

    engine.send(Command::Analyse {
        req: 1,
        input: format!("{base}/media/Test%20Clip.mp4"),
        single_item: true,
    });
    let result = wait_for(&engine, Duration::from_secs(20), |e| match e {
        Event::Analysed { req: 1, result } => Some(result),
        _ => None,
    })
    .expect("analysis succeeded");
    assert_eq!(result.source.id, "direct");
    let Analysis::Media(media) = &result.analysis else {
        panic!("expected media")
    };
    assert_eq!(media.title, "Test Clip");

    let sel = Selection {
        kind: OutputKind::Video,
        video_quality: VideoQuality::Best,
        container: Container::Mkv,
        ..Selection::default()
    };
    let plan = planner::plan(media, &sel).expect("plan");
    let spec = analyze::media_job(&result, media, sel, plan, &settings);
    engine.send(Command::Enqueue {
        items: vec![spec.clone()],
        paused: false,
    });
    // Enqueueing the same item twice is refused.
    engine.send(Command::Enqueue {
        items: vec![spec],
        paused: false,
    });

    let mut warned_duplicate = false;
    let status = wait_for(&engine, Duration::from_secs(60), |e| match e {
        Event::Notice { text, .. } if text.contains("already in the queue") => {
            warned_duplicate = true;
            None
        }
        Event::JobUpdated { status, .. } if status.state.is_finished() => Some(status),
        _ => None,
    });
    assert_eq!(
        status.state,
        JobState::Completed,
        "job failed: {:?}",
        status.error
    );
    let out = status.output.expect("output path");
    assert_eq!(out.file_name().and_then(|n| n.to_str()), Some("Test Clip.mkv"));
    assert!(out.starts_with(&settings.video_dir));
    assert!(warned_duplicate);
    // temp folder cleaned up
    assert!(!settings.video_dir.join(".embergrab-tmp").exists());

    engine.send(Command::QueryHistory(HistoryFilter::default()));
    let entries = wait_for(&engine, Duration::from_secs(10), |e| match e {
        Event::History { entries, .. } => Some(entries),
        _ => None,
    });
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].status, "completed");

    // Second analysis of the same link reports the earlier download.
    engine.send(Command::Analyse {
        req: 2,
        input: format!("{base}/media/Test%20Clip.mp4"),
        single_item: true,
    });
    let again = wait_for(&engine, Duration::from_secs(20), |e| match e {
        Event::Analysed { req: 2, result } => Some(result),
        _ => None,
    })
    .expect("analysis");
    assert!(again.already_downloaded.is_some());

    // Clearing history never deletes files.
    engine.send(Command::ClearHistory);
    std::thread::sleep(Duration::from_millis(200));
    assert!(out.exists());
    engine.shutdown();
}

#[test]
fn interrupted_queue_is_recovered_as_paused() {
    let root = tempfile::tempdir().expect("tmp");
    let rt = tokio::runtime::Runtime::new().expect("rt");
    let st = ServerState::new(common::pattern(4_000_000, 9), "video/mp4");
    *st.chunk_delay_ms.lock().unwrap() = 20; // slow, so it's still running when we stop
    let base = rt.block_on(serve(st));
    let (paths, _) = setup(root.path());

    let mut engine = Engine::start(paths.clone(), Arc::new(|| {})).expect("start");
    let settings = wait_for(&engine, Duration::from_secs(10), |e| match e {
        Event::Ready { settings, .. } => Some(*settings),
        _ => None,
    });
    engine.send(Command::Analyse {
        req: 1,
        input: format!("{base}/big.mp4"),
        single_item: true,
    });
    let result = wait_for(&engine, Duration::from_secs(20), |e| match e {
        Event::Analysed { result, .. } => Some(result),
        _ => None,
    })
    .expect("analysis");
    let Analysis::Media(media) = &result.analysis else {
        panic!()
    };
    let sel = Selection {
        container: Container::Mp4,
        ..Selection::default()
    };
    let plan = planner::plan(media, &sel).expect("plan");
    engine.send(Command::Enqueue {
        items: vec![analyze::media_job(&result, media, sel, plan, &settings)],
        paused: false,
    });
    wait_for(&engine, Duration::from_secs(20), |e| match e {
        Event::JobUpdated { status, .. } if status.progress.downloaded > 100_000 => Some(()),
        _ => None,
    });
    engine.shutdown();
    drop(engine);

    let engine = Engine::start(paths, Arc::new(|| {})).expect("restart");
    let jobs = wait_for(&engine, Duration::from_secs(10), |e| match e {
        Event::Ready { jobs, .. } => Some(jobs),
        _ => None,
    });
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].status.state, JobState::Paused);
    // Partial data was kept for resuming.
    let temp = embergrab_engine::paths::job_temp_dir(&settings.video_dir, jobs[0].id);
    assert!(temp.join("media.mp4.part").exists());
}
