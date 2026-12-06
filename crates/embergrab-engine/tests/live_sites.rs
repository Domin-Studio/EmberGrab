#![allow(clippy::unwrap_used, clippy::print_stderr)] // opt-in live test
//! Live end-to-end checks against real websites, using openly licensed
//! content only (Blender Foundation open movies, CC BY).
//!
//! Never part of a normal test run. Run explicitly with:
//!
//! ```text
//! cargo test -p embergrab-engine --test live_sites -- --ignored --nocapture
//! ```
//!
//! Everything (components, downloads, database) goes to `test-output/live/`
//! in the repository (git-ignored), or to `$EMBERGRAB_LIVE_DIR`.

use embergrab_core::media::{Analysis, AudioFormat, Container};
use embergrab_core::planner::{self, AudioQuality, OutputKind, Selection, VideoQuality};
use embergrab_core::settings::Settings;
use embergrab_engine::analyze;
use embergrab_engine::job::JobState;
use embergrab_engine::paths::AppPaths;
use embergrab_engine::tools::{Component, ComponentInfo};
use embergrab_engine::{Command, Engine, Event};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    std::env::var_os("EMBERGRAB_LIVE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-output/live"))
}

fn wait_for<T>(engine: &Engine, timeout: Duration, mut f: impl FnMut(Event) -> Option<T>) -> Option<T> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        while let Some(e) = engine.try_recv() {
            if let Some(v) = f(e) {
                return Some(v);
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

struct Case {
    name: &'static str,
    url: &'static str,
    kind: OutputKind,
}

const CASES: &[Case] = &[
    Case {
        name: "YouTube video",
        url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
        kind: OutputKind::Video,
    },
    Case {
        name: "YouTube audio (MP3)",
        url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
        kind: OutputKind::Audio,
    },
    Case {
        name: "Internet Archive video",
        url: "https://archive.org/details/BigBuckBunny_124",
        kind: OutputKind::Video,
    },
];

#[test]
#[ignore = "contacts real websites; run with --ignored"]
fn live_sites() {
    let root = root();
    std::fs::create_dir_all(&root).unwrap();
    let paths = AppPaths::with_roots(&root.join("cfg"), &root.join("data"), &root.join("Downloads"));
    // Start clean each run so duplicates don't interfere (components are kept).
    let _ = std::fs::remove_dir_all(root.join("Downloads"));
    let _ = std::fs::remove_file(&paths.db_path);
    embergrab_engine::settings_file::save(&paths.settings_path, &Settings::default()).unwrap();

    let mut engine = Engine::start(paths, Arc::new(|| {})).unwrap();
    let mut components: Vec<ComponentInfo> = Vec::new();
    let settings = wait_for(&engine, Duration::from_secs(30), |e| match e {
        Event::Ready { settings, .. } => Some(*settings),
        _ => None,
    })
    .expect("engine ready");
    wait_for(&engine, Duration::from_secs(60), |e| match e {
        Event::Components(c) => {
            components = c;
            Some(())
        }
        _ => None,
    })
    .expect("component report");

    // Install what's missing through EmberGrab's own installer.
    for c in [Component::YtDlp, Component::Ffmpeg, Component::Deno] {
        let have = components.iter().any(|i| i.component == c && i.installed());
        if have {
            eprintln!("[components] {} already available", c.name());
            continue;
        }
        eprintln!("[components] installing {} …", c.name());
        engine.send(Command::InstallComponent(c));
        let r = wait_for(&engine, Duration::from_secs(600), |e| match e {
            Event::InstallFinished { component, result } if component == c => Some(result),
            _ => None,
        })
        .expect("install finished in time");
        eprintln!("[components] {} → {r:?}", c.name());
        assert!(r.is_ok(), "installing {} failed", c.name());
    }
    engine.send(Command::RefreshComponents { check_latest: false });
    if let Some(list) = wait_for(&engine, Duration::from_secs(60), |e| match e {
        Event::Components(c) => Some(c),
        _ => None,
    }) {
        for i in list {
            eprintln!(
                "[components] {} {:?} at {:?}",
                i.component.name(),
                i.version,
                i.path
            );
        }
    }

    let mut report = Vec::new();
    for (n, case) in CASES.iter().enumerate() {
        let req = n as u64 + 1;
        eprintln!("\n=== {} — {}", case.name, case.url);
        engine.send(Command::Analyse {
            req,
            input: case.url.into(),
            single_item: true,
        });
        let analysed = wait_for(&engine, Duration::from_secs(240), |e| match e {
            Event::Analysed { req: r, result } if r == req => Some(result),
            _ => None,
        });
        let result = match analysed {
            None => {
                report.push(format!("{}: analysis timed out", case.name));
                continue;
            }
            Some(Err(f)) => {
                eprintln!("analysis failed: {:?} — {}", f.kind, f.detail);
                report.push(format!("{}: ANALYSIS FAILED ({:?})", case.name, f.kind));
                continue;
            }
            Some(Ok(r)) => r,
        };
        let Analysis::Media(media) = &result.analysis else {
            report.push(format!("{}: expected a single video, got a playlist", case.name));
            continue;
        };
        eprintln!(
            "source={} ({:?}) title={:?} duration={:?} formats={} qualities={:?} subtitles={}",
            result.source.name,
            result.source.level,
            media.title,
            media.duration,
            media.formats.len(),
            media.available_qualities(),
            media.subtitles.len()
        );
        let sel = match case.kind {
            OutputKind::Audio => Selection {
                kind: OutputKind::Audio,
                audio_format: AudioFormat::Mp3,
                audio_quality: AudioQuality::Kbps(128),
                ..Selection::default()
            },
            _ => Selection {
                kind: OutputKind::Video,
                video_quality: VideoQuality::Smallest,
                container: Container::Mkv,
                ..Selection::default()
            },
        };
        let plan = match planner::plan(media, &sel) {
            Ok(p) => p,
            Err(e) => {
                report.push(format!("{}: PLAN FAILED ({e})", case.name));
                continue;
            }
        };
        eprintln!(
            "plan: {:?} + {:?} → .{} ({:?}), est. {:?} bytes",
            plan.video.as_ref().map(|v| &v.description),
            plan.audio.as_ref().map(|a| &a.description),
            plan.final_ext,
            plan.impact,
            plan.estimated_size
        );
        let spec = analyze::media_job(&result, media, sel, plan, &settings);
        engine.send(Command::Enqueue {
            items: vec![spec],
            paused: false,
        });
        let status = wait_for(&engine, Duration::from_secs(900), |e| match e {
            Event::JobUpdated { status, .. } if status.state.is_finished() => Some(status),
            Event::Notice { text, .. } => {
                eprintln!("notice: {text}");
                None
            }
            _ => None,
        });
        match status {
            Some(s) if s.state == JobState::Completed => {
                let out = s.output.clone().unwrap_or_default();
                let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
                eprintln!("OK → {} ({size} bytes)", out.display());
                report.push(format!("{}: OK ({} bytes, {})", case.name, size, out.display()));
            }
            Some(s) => {
                let e = s
                    .error
                    .as_ref()
                    .map(|e| format!("{:?}: {}", e.kind, e.detail))
                    .unwrap_or_default();
                eprintln!("FAILED: {e}");
                report.push(format!("{}: DOWNLOAD FAILED ({e})", case.name));
            }
            None => report.push(format!("{}: download timed out", case.name)),
        }
    }
    engine.shutdown();

    eprintln!("\n==== Live results ====");
    for r in &report {
        eprintln!("{r}");
    }
    assert!(
        report.iter().all(|r| r.contains(": OK")),
        "some live checks failed"
    );
}

/// Playlists: a video link inside a playlist offers the whole list; the list
/// is analysed and the first items are downloaded into a playlist folder.
#[test]
#[ignore = "contacts real websites; run with --ignored"]
fn live_playlists() {
    let root = root().join("playlists");
    std::fs::create_dir_all(&root).unwrap();
    // Share the components installed by `live_sites`.
    let shared = root.parent().unwrap().join("data").join("tools");
    let paths = AppPaths::with_roots(&root.join("cfg"), &root.join("data"), &root.join("Downloads"));
    if shared.is_dir() && !paths.tools_dir.exists() {
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        copy_dir(&shared, &paths.tools_dir);
    }
    let _ = std::fs::remove_dir_all(root.join("Downloads"));
    let _ = std::fs::remove_file(&paths.db_path);
    embergrab_engine::settings_file::save(&paths.settings_path, &Settings::default()).unwrap();
    let mut engine = Engine::start(paths, Arc::new(|| {})).unwrap();
    let settings = wait_for(&engine, Duration::from_secs(30), |e| match e {
        Event::Ready { settings, .. } => Some(*settings),
        _ => None,
    })
    .expect("engine ready");

    let links = [
        (
            "Private playlist",
            "https://www.youtube.com/watch?v=pgxagbPrVmM&list=PLkwdmLauRNDbISdG-uk8hTLj3WRbpSUIj",
        ),
        (
            "YouTube Mix",
            "https://www.youtube.com/watch?v=IzvlNuKSgwA&list=RDMMIzvlNuKSgwA&start_radio=1",
        ),
    ];
    let mut report = Vec::new();
    let mut req = 100;
    for (name, link) in links {
        eprintln!("\n=== {name} — {link}");
        // 1. The video link analyses as a single video with a playlist hint.
        req += 1;
        engine.send(Command::Analyse {
            req,
            input: link.into(),
            single_item: true,
        });
        let single = wait_for(&engine, Duration::from_secs(240), |e| match e {
            Event::Analysed { req: r, result } if r == req => Some(result),
            _ => None,
        });
        let Some(Ok(single)) = single else {
            report.push(format!("{name}: single-video analysis failed: {single:?}"));
            continue;
        };
        let Some(hint) = single.playlist_hint.clone() else {
            report.push(format!("{name}: no playlist offered"));
            continue;
        };
        if let Analysis::Media(m) = &single.analysis {
            eprintln!("video: {:?} — playlist offered: {hint}", m.title);
        }
        // 2. The playlist itself.
        req += 1;
        engine.send(Command::Analyse {
            req,
            input: hint.clone(),
            single_item: false,
        });
        let pl = wait_for(&engine, Duration::from_secs(300), |e| match e {
            Event::Analysed { req: r, result } if r == req => Some(result),
            _ => None,
        });
        let pl_result = match pl {
            Some(Ok(r)) => r,
            // A private playlist must be explained, not shown as a generic error.
            Some(Err(f))
                if name.starts_with("Private") && f.kind == embergrab_core::errors::ErrorKind::Private =>
            {
                eprintln!("reported as private: {}", f.user_message());
                report.push(format!("{name}: OK (reported as private)"));
                continue;
            }
            other => {
                report.push(format!("{name}: playlist analysis failed: {other:?}"));
                continue;
            }
        };
        let Analysis::Playlist(p) = &pl_result.analysis else {
            report.push(format!("{name}: expected a playlist"));
            continue;
        };
        eprintln!("playlist: {:?} with {} entries", p.title, p.entries.len());
        for e in p.entries.iter().take(5) {
            eprintln!("  {:>3}. {:?} ({:?}s)", e.index, e.title, e.duration);
        }
        // 3. Download the first two items at the smallest quality.
        let indices: Vec<usize> = p.entries.iter().take(2).map(|e| e.index).collect();
        let sel = Selection {
            kind: OutputKind::Video,
            video_quality: VideoQuality::Smallest,
            container: Container::Mkv,
            ..Selection::default()
        };
        let jobs = analyze::playlist_jobs(&pl_result, p, &indices, &sel, &settings);
        let n = jobs.len();
        engine.send(Command::Enqueue {
            items: jobs,
            paused: false,
        });
        let mut done = Vec::new();
        let finished = wait_for(&engine, Duration::from_secs(1200), |e| {
            if let Event::JobUpdated { status, .. } = e
                && status.state.is_finished()
            {
                done.push(status);
                if done.len() == n {
                    return Some(());
                }
            }
            None
        });
        if finished.is_none() {
            report.push(format!("{name}: downloads timed out"));
            continue;
        }
        for s in &done {
            match (&s.state, &s.output) {
                (JobState::Completed, Some(out)) => {
                    let size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
                    eprintln!("OK → {} ({size} bytes)", out.display());
                    report.push(format!("{name}: OK {}", out.display()));
                }
                _ => {
                    let e = s
                        .error
                        .as_ref()
                        .map(|e| format!("{:?}: {}", e.kind, e.detail))
                        .unwrap_or_default();
                    report.push(format!("{name}: item FAILED ({e})"));
                }
            }
        }
    }
    engine.shutdown();
    eprintln!("\n==== Live playlist results ====");
    for r in &report {
        eprintln!("{r}");
    }
    assert!(
        !report.is_empty() && report.iter().all(|r| r.contains(": OK")),
        "some playlist checks failed"
    );
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}
