//! The download manager: an actor owning the queue.
//!
//! The UI sends [`Command`]s and receives [`Event`]s; it never blocks on I/O.
//! Each running job is a Tokio task with its own cancellation token. One
//! failing job never affects the others.

use crate::analyze::{self, AnalyseCtx, AnalysisResult};
use crate::ffmpeg::Ffmpeg;
use crate::job::{
    ConvertTarget, JobId, JobKind, JobSnapshot, JobSpec, JobState, JobStatus, Phase, Progress, now_ts,
};
use crate::net::{self, RateLimiter};
use crate::paths::{self, AppPaths};
use crate::store::{HistoryEntry, HistoryFilter, Store};
use crate::thumbs::{self, Thumb};
use crate::tools::{self, Component, ComponentInfo, ToolPaths};
use crate::worker::{self, Finished, WorkerCtx};
use embergrab_core::errors::{ErrorKind, Failure};
use embergrab_core::settings::Settings;
use embergrab_core::url_policy::UrlPolicy;
use embergrab_core::ytdlp::EngineEnv;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveTo {
    Up,
    Down,
    Top,
    Bottom,
}

#[derive(Debug)]
pub enum Command {
    Analyse {
        req: u64,
        input: String,
        single_item: bool,
    },
    CancelAnalysis {
        req: u64,
    },
    Enqueue {
        items: Vec<JobSpec>,
        paused: bool,
    },
    Pause(JobId),
    Resume(JobId),
    Cancel(JobId),
    Retry(JobId),
    Remove(JobId),
    Move {
        id: JobId,
        to: MoveTo,
    },
    PauseAll,
    ResumeAll,
    ClearFinished,
    Convert {
        input: PathBuf,
        target: ConvertTarget,
        output_dir: PathBuf,
    },
    SetSettings(Box<Settings>),
    RefreshComponents {
        check_latest: bool,
    },
    /// Looks for a newer EmberGrab release (never installs anything).
    CheckAppUpdate,
    InstallComponent(Component),
    CancelInstall,
    Thumbnail(String),
    QueryHistory(HistoryFilter),
    DeleteHistory(i64),
    ClearHistory,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub enum Event {
    Ready {
        jobs: Vec<JobSnapshot>,
        settings: Box<Settings>,
        interrupted: usize,
    },
    Analysed {
        req: u64,
        result: Result<Box<AnalysisResult>, Failure>,
    },
    JobAdded(JobSnapshot),
    JobUpdated {
        id: JobId,
        status: JobStatus,
    },
    JobRemoved(JobId),
    Reordered(Vec<(JobId, i64)>),
    Components(Vec<ComponentInfo>),
    InstallProgress {
        component: Component,
        downloaded: u64,
        total: Option<u64>,
    },
    InstallFinished {
        component: Component,
        result: Result<(), String>,
    },
    Thumbnail {
        url: String,
        image: Option<Arc<Thumb>>,
    },
    History {
        entries: Vec<HistoryEntry>,
        sources: Vec<String>,
    },
    Notice {
        level: Level,
        text: String,
    },
    SettingsSaved(Box<Settings>),
    AppUpdate(AppUpdate),
}

/// Result of [`Command::CheckAppUpdate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppUpdate {
    /// A newer release exists: its tag and download page.
    Available {
        version: String,
        url: String,
    },
    UpToDate,
    /// No release has been published yet.
    NoReleases,
    Failed(String),
}

/// Delivers events to the UI and wakes it.
#[derive(Clone)]
pub struct Sink {
    tx: std::sync::mpsc::Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Sink {
    pub fn new(tx: std::sync::mpsc::Sender<Event>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self { tx, wake }
    }
    pub fn send(&self, e: Event) {
        if self.tx.send(e).is_ok() {
            (self.wake)();
        }
    }
    fn notice(&self, level: Level, text: impl Into<String>) {
        self.send(Event::Notice {
            level,
            text: text.into(),
        });
    }
}

enum Internal {
    Progress(JobId, Progress),
    Done(JobId, Result<Finished, Failure>),
    ToolsChanged(ToolPaths),
    InstallDone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopReason {
    Pause,
    Cancel,
    Remove,
}

struct Entry {
    spec: Arc<JobSpec>,
    status: JobStatus,
    position: i64,
    cancel: Option<CancellationToken>,
    stop: Option<StopReason>,
    retry_at: Option<Instant>,
}

impl Entry {
    fn snapshot(&self, id: JobId) -> JobSnapshot {
        JobSnapshot {
            id,
            position: self.position,
            spec: self.spec.clone(),
            status: self.status.clone(),
        }
    }
}

pub struct Manager {
    paths: AppPaths,
    store: Store,
    settings: Settings,
    client: reqwest::Client,
    tools: ToolPaths,
    ffmpeg: Option<Ffmpeg>,
    limiter: RateLimiter,
    sink: Sink,
    jobs: BTreeMap<JobId, Entry>,
    analyses: HashMap<u64, CancellationToken>,
    install: Option<(Component, CancellationToken)>,
    thumbs_inflight: HashSet<String>,
    internal_tx: mpsc::UnboundedSender<Internal>,
    internal_rx: mpsc::UnboundedReceiver<Internal>,
}

fn retry_delay(attempt: u32) -> Duration {
    Duration::from_secs(match attempt {
        0 | 1 => 10,
        2 => 30,
        _ => 90,
    })
}

impl Manager {
    pub fn new(paths: AppPaths, store: Store, mut settings: Settings, sink: Sink) -> Self {
        let (vd, ad, pd) = paths.default_media_dirs();
        if settings.video_dir.as_os_str().is_empty() {
            settings.video_dir = vd;
        }
        if settings.audio_dir.as_os_str().is_empty() {
            settings.audio_dir = ad;
        }
        if settings.playlist_dir.as_os_str().is_empty() {
            settings.playlist_dir = pd;
        }
        settings.normalize();
        let policy = UrlPolicy {
            allow_local_network: settings.allow_local_network,
        };
        let client = net::client(policy).unwrap_or_else(|e| {
            tracing::error!("HTTP client setup failed ({e}); using defaults");
            reqwest::Client::new()
        });
        let tools = tools::discover(&paths.tools_dir);
        let ffmpeg = tools
            .ffmpeg
            .clone()
            .map(|f| Ffmpeg::new(f, tools.ffprobe.clone()));
        let (internal_tx, internal_rx) = mpsc::unbounded_channel();
        Self {
            limiter: RateLimiter::new(settings.speed_limit),
            paths,
            store,
            settings,
            client,
            tools,
            ffmpeg,
            sink,
            jobs: BTreeMap::new(),
            analyses: HashMap::new(),
            install: None,
            thumbs_inflight: HashSet::new(),
            internal_tx,
            internal_rx,
        }
    }

    fn policy(&self) -> UrlPolicy {
        UrlPolicy {
            allow_local_network: self.settings.allow_local_network,
        }
    }

    /// Restores the persisted queue. Jobs that were running when EmberGrab
    /// stopped become paused (or queued, if the user enabled auto-resume).
    fn recover(&mut self) -> usize {
        let mut interrupted = 0;
        match self.store.load_jobs() {
            Ok(jobs) => {
                for snap in jobs {
                    let mut status = snap.status;
                    if status.state.is_active() || status.state == JobState::Queued {
                        if status.state.is_active() {
                            interrupted += 1;
                        }
                        status.state = if self.settings.resume_on_startup {
                            JobState::Queued
                        } else {
                            JobState::Paused
                        };
                        status.progress = Progress {
                            phase: Phase::Waiting,
                            ..status.progress
                        };
                        status.progress.speed = 0.0;
                        status.progress.eta = None;
                        if status.state == JobState::Paused {
                            status.notice =
                                Some("Interrupted when EmberGrab closed. Resume to continue.".into());
                        }
                        let _ = self.store.update_status(snap.id, &status);
                    }
                    self.jobs.insert(
                        snap.id,
                        Entry {
                            spec: snap.spec,
                            status,
                            position: snap.position,
                            cancel: None,
                            stop: None,
                            retry_at: None,
                        },
                    );
                }
            }
            Err(e) => {
                tracing::error!("could not load the queue: {e}");
                self.sink
                    .notice(Level::Error, format!("The saved queue couldn't be loaded: {e}"));
            }
        }
        interrupted
    }

    pub async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Command>) {
        let interrupted = self.recover();
        let mut snaps: Vec<JobSnapshot> = self.jobs.iter().map(|(id, e)| e.snapshot(*id)).collect();
        snaps.sort_by_key(|s| s.position);
        self.sink.send(Event::Ready {
            jobs: snaps,
            settings: Box::new(self.settings.clone()),
            interrupted,
        });
        self.refresh_components(self.settings.check_component_updates);
        if self.settings.check_component_updates {
            self.check_app_update();
        }
        {
            let dir = self.paths.thumb_cache_dir.clone();
            tokio::task::spawn_blocking(move || thumbs::prune(&dir, Duration::from_secs(30 * 24 * 3600)));
        }
        self.schedule();

        loop {
            let next_retry = self.jobs.values().filter_map(|e| e.retry_at).min();
            let retry_sleep = async {
                match next_retry {
                    Some(t) => tokio::time::sleep_until(t).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                cmd = rx.recv() => match cmd {
                    None | Some(Command::Shutdown) => break,
                    Some(c) => self.handle(c),
                },
                Some(msg) = self.internal_rx.recv() => self.internal(msg),
                _ = retry_sleep => {
                    let now = Instant::now();
                    for e in self.jobs.values_mut() {
                        if e.retry_at.is_some_and(|t| t <= now) {
                            e.retry_at = None;
                        }
                    }
                    self.schedule();
                }
            }
        }
        // Shutdown: stop running jobs but keep them resumable.
        for (id, e) in self.jobs.iter_mut() {
            if let Some(c) = e.cancel.take() {
                c.cancel();
                e.status.state = JobState::Paused;
                e.status.notice = Some("Paused when EmberGrab closed.".into());
                let _ = self.store.update_status(*id, &e.status);
            }
        }
        // Give workers a moment to kill their processes and flush files.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Analyse {
                req,
                input,
                single_item,
            } => self.analyse(req, input, single_item),
            Command::CancelAnalysis { req } => {
                if let Some(c) = self.analyses.remove(&req) {
                    c.cancel();
                }
            }
            Command::Enqueue { items, paused } => self.enqueue(items, paused),
            Command::Pause(id) => self.stop(id, StopReason::Pause),
            Command::Resume(id) => self.resume(id),
            Command::Cancel(id) => self.stop(id, StopReason::Cancel),
            Command::Retry(id) => self.retry(id),
            Command::Remove(id) => self.stop(id, StopReason::Remove),
            Command::Move { id, to } => self.move_job(id, to),
            Command::PauseAll => {
                let ids: Vec<JobId> = self
                    .jobs
                    .iter()
                    .filter(|(_, e)| !e.status.state.is_finished() && e.status.state != JobState::Paused)
                    .map(|(i, _)| *i)
                    .collect();
                for id in ids {
                    self.stop(id, StopReason::Pause);
                }
            }
            Command::ResumeAll => {
                let ids: Vec<JobId> = self
                    .jobs
                    .iter()
                    .filter(|(_, e)| e.status.state == JobState::Paused)
                    .map(|(i, _)| *i)
                    .collect();
                for id in ids {
                    self.resume(id);
                }
            }
            Command::ClearFinished => {
                let ids: Vec<JobId> = self
                    .jobs
                    .iter()
                    .filter(|(_, e)| e.status.state.is_finished())
                    .map(|(i, _)| *i)
                    .collect();
                for id in ids {
                    self.remove_entry(id);
                }
            }
            Command::Convert {
                input,
                target,
                output_dir,
            } => self.convert(input, target, output_dir),
            Command::SetSettings(s) => self.set_settings(*s),
            Command::RefreshComponents { check_latest } => self.refresh_components(check_latest),
            Command::CheckAppUpdate => self.check_app_update(),
            Command::InstallComponent(c) => self.install(c),
            Command::CancelInstall => {
                if let Some((_, c)) = &self.install {
                    c.cancel();
                }
            }
            Command::Thumbnail(url) => self.thumbnail(url),
            Command::QueryHistory(f) => self.query_history(f),
            Command::DeleteHistory(id) => {
                if let Err(e) = self.store.delete_history(id) {
                    self.sink
                        .notice(Level::Error, format!("Couldn't remove the history entry: {e}"));
                }
            }
            Command::ClearHistory => match self.store.clear_history() {
                Ok(()) => self.sink.notice(
                    Level::Info,
                    "History cleared. Your downloaded files were not touched.",
                ),
                Err(e) => self
                    .sink
                    .notice(Level::Error, format!("Couldn't clear history: {e}")),
            },
            Command::Shutdown => {}
        }
    }

    // ---- analysis -----------------------------------------------------------

    fn analyse(&mut self, req: u64, input: String, single_item: bool) {
        let cancel = CancellationToken::new();
        self.analyses.insert(req, cancel.clone());
        let client = self.client.clone();
        let policy = self.policy();
        let tools = self.tools.clone();
        let cache = self.paths.cache_dir.join("yt-dlp");
        let store = self.store.clone();
        let sink = self.sink.clone();
        tokio::spawn(async move {
            let env = EngineEnv {
                ffmpeg_dir: tools.ffmpeg_dir(),
                deno: tools.deno.as_deref(),
                cache_dir: Some(&cache),
            };
            let ctx = AnalyseCtx {
                client: &client,
                policy,
                yt_dlp: tools.yt_dlp.as_deref(),
                env,
            };
            let result = analyze::analyse(&ctx, &input, single_item, &cancel)
                .await
                .map(|mut r| {
                    r.in_queue = store.job_with_key(&r.dedupe_key).ok().flatten().is_some();
                    r.already_downloaded = store.completed_with_key(&r.dedupe_key).ok().flatten();
                    Box::new(r)
                });
            if let Err(f) = &result {
                tracing::info!(kind = ?f.kind, "analysis failed: {}", f.detail);
            }
            if result.as_ref().is_err_and(|f| f.kind == ErrorKind::Cancelled) {
                return;
            }
            sink.send(Event::Analysed { req, result });
        });
    }

    // ---- queue ----------------------------------------------------------------

    fn enqueue(&mut self, items: Vec<JobSpec>, paused: bool) {
        let mut skipped = 0;
        for spec in items {
            let dup = self.jobs.values().any(|e| {
                !e.status.state.is_finished()
                    && e.spec.dedupe_key == spec.dedupe_key
                    && e.spec.kind == spec.kind
            });
            if dup {
                skipped += 1;
                continue;
            }
            let mut status = JobStatus::new(now_ts());
            if paused {
                status.state = JobState::Paused;
            }
            match self.store.insert_job(&spec, &status) {
                Ok((id, position)) => {
                    let e = Entry {
                        spec: Arc::new(spec),
                        status,
                        position,
                        cancel: None,
                        stop: None,
                        retry_at: None,
                    };
                    self.sink.send(Event::JobAdded(e.snapshot(id)));
                    self.jobs.insert(id, e);
                }
                Err(e) => self
                    .sink
                    .notice(Level::Error, format!("Couldn't add to the queue: {e}")),
            }
        }
        if skipped > 0 {
            self.sink.notice(
                Level::Warning,
                format!("{skipped} item(s) were already in the queue and were skipped."),
            );
        }
        self.schedule();
    }

    fn convert(&mut self, input: PathBuf, target: ConvertTarget, output_dir: PathBuf) {
        if !input.is_file() {
            self.sink.notice(Level::Error, "That file no longer exists.");
            return;
        }
        let title = input
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("converted")
            .to_string();
        let spec = JobSpec {
            kind: JobKind::Convert {
                input: input.clone(),
                target,
            },
            url: input.display().to_string(),
            title,
            source_id: "local".into(),
            source_name: "Conversion".into(),
            thumbnail: None,
            output_dir,
            playlist: None,
            number_in_playlist: false,
            dedupe_key: format!("convert:{}:{}", input.display(), target.label()),
        };
        self.enqueue(vec![spec], false);
    }

    fn running(&self) -> usize {
        self.jobs.values().filter(|e| e.cancel.is_some()).count()
    }

    fn schedule(&mut self) {
        let max = self.settings.max_concurrent as usize;
        let now = Instant::now();
        while self.running() < max {
            let next = self
                .jobs
                .iter()
                .filter(|(_, e)| {
                    e.status.state == JobState::Queued
                        && e.cancel.is_none()
                        && e.retry_at.is_none_or(|t| t <= now)
                })
                .min_by_key(|(_, e)| e.position)
                .map(|(id, _)| *id);
            let Some(id) = next else { break };
            self.start(id);
        }
    }

    fn worker_ctx(&self) -> WorkerCtx {
        let ytdlp_jobs = self.jobs.values().filter(|e| e.cancel.is_some()).count() as u64 + 1;
        WorkerCtx {
            client: self.client.clone(),
            tools: self.tools.clone(),
            ffmpeg: self.ffmpeg.clone(),
            cache_dir: self.paths.cache_dir.join("yt-dlp"),
            limiter: self.limiter.clone(),
            ytdlp_rate: self.settings.speed_limit.map(|l| (l / ytdlp_jobs).max(16 * 1024)),
            policy: self.policy(),
        }
    }

    fn start(&mut self, id: JobId) {
        let ctx = self.worker_ctx();
        let Some(e) = self.jobs.get_mut(&id) else { return };
        let cancel = CancellationToken::new();
        e.cancel = Some(cancel.clone());
        e.stop = None;
        e.retry_at = None;
        e.status.state = JobState::Downloading;
        e.status.error = None;
        e.status.attempts += 1;
        e.status.progress = Progress {
            phase: Phase::Starting,
            ..Progress::default()
        };
        let _ = self.store.update_status(id, &e.status);
        self.sink.send(Event::JobUpdated {
            id,
            status: e.status.clone(),
        });
        let spec = e.spec.clone();
        let tx = self.internal_tx.clone();
        tokio::spawn(async move {
            let ptx = tx.clone();
            let result = worker::run(&ctx, id, &spec, &cancel, move |p| {
                let _ = ptx.send(Internal::Progress(id, p));
            })
            .await;
            let _ = tx.send(Internal::Done(id, result));
        });
    }

    fn internal(&mut self, msg: Internal) {
        match msg {
            Internal::Progress(id, p) => {
                if let Some(e) = self.jobs.get_mut(&id)
                    && e.cancel.is_some()
                    && e.stop.is_none()
                {
                    e.status.state = match p.phase {
                        Phase::Merging | Phase::Converting | Phase::Validating | Phase::Finishing => {
                            JobState::Processing
                        }
                        _ => JobState::Downloading,
                    };
                    // Keep byte counters through processing phases for display.
                    if matches!(p.phase, Phase::Downloading { .. } | Phase::Starting) {
                        e.status.progress = p;
                    } else {
                        e.status.progress = Progress {
                            phase: p.phase,
                            fraction: p.fraction,
                            speed: 0.0,
                            eta: None,
                            ..e.status.progress
                        };
                    }
                    self.sink.send(Event::JobUpdated {
                        id,
                        status: e.status.clone(),
                    });
                }
            }
            Internal::Done(id, result) => self.finish(id, result),
            Internal::ToolsChanged(t) => {
                self.ffmpeg = t.ffmpeg.clone().map(|f| Ffmpeg::new(f, t.ffprobe.clone()));
                self.tools = t;
            }
            Internal::InstallDone => {
                self.install = None;
                self.refresh_components(false);
            }
        }
    }

    fn finish(&mut self, id: JobId, result: Result<Finished, Failure>) {
        let Some(e) = self.jobs.get_mut(&id) else { return };
        e.cancel = None;
        let stop = e.stop.take();
        let now = now_ts();
        match (result, stop) {
            (_, Some(StopReason::Remove)) => {
                let temp = paths::job_temp_dir(&e.spec.output_dir, id);
                tokio::spawn(async move { worker::cleanup_temp(&temp).await });
                self.remove_entry(id);
            }
            (Err(f), Some(StopReason::Pause)) if f.kind == ErrorKind::Cancelled => {
                e.status.state = JobState::Paused;
                e.status.progress.speed = 0.0;
                e.status.progress.eta = None;
                e.status.notice = None;
                self.persist_and_emit(id);
            }
            (Err(_), Some(StopReason::Cancel))
            | (
                Err(Failure {
                    kind: ErrorKind::Cancelled,
                    ..
                }),
                _,
            ) => {
                let temp = paths::job_temp_dir(&e.spec.output_dir, id);
                tokio::spawn(async move { worker::cleanup_temp(&temp).await });
                e.status.state = JobState::Cancelled;
                e.status.progress = Progress::default();
                e.status.finished_at = Some(now);
                self.persist_and_emit(id);
            }
            (Ok(done), _) => {
                e.status.state = JobState::Completed;
                e.status.progress = Progress {
                    phase: Phase::Finishing,
                    downloaded: done.size,
                    total: Some(done.size),
                    speed: 0.0,
                    eta: None,
                    fraction: Some(1.0),
                };
                e.status.output = Some(done.output.clone());
                e.status.extra_files = done.extra_files;
                e.status.file_size = Some(done.size);
                e.status.notice = done.notice;
                e.status.finished_at = Some(now);
                let entry = history_entry(&e.spec, &e.status);
                if let Err(err) = self.store.add_history(Some(id), &entry) {
                    tracing::warn!("history write failed: {err}");
                }
                self.persist_and_emit(id);
            }
            (Err(f), _) => {
                tracing::warn!(job = id, kind = ?f.kind, "job failed: {}", f.detail);
                let auto = self.settings.auto_retry
                    && f.kind.is_transient()
                    && e.status.attempts <= self.settings.max_retries;
                if auto {
                    let delay = retry_delay(e.status.attempts);
                    e.status.state = JobState::Queued;
                    e.status.notice =
                        Some(format!("{} Retrying in {} s.", f.user_message(), delay.as_secs()));
                    e.status.error = Some(f);
                    e.retry_at = Some(Instant::now() + delay);
                } else {
                    e.status.state = JobState::Failed;
                    e.status.progress.speed = 0.0;
                    e.status.progress.eta = None;
                    e.status.error = Some(f);
                    e.status.finished_at = Some(now);
                    let entry = history_entry(&e.spec, &e.status);
                    let _ = self.store.add_history(Some(id), &entry);
                }
                self.persist_and_emit(id);
            }
        }
        self.schedule();
    }

    fn persist_and_emit(&mut self, id: JobId) {
        if let Some(e) = self.jobs.get(&id) {
            if let Err(err) = self.store.update_status(id, &e.status) {
                tracing::warn!("could not save job {id}: {err}");
            }
            self.sink.send(Event::JobUpdated {
                id,
                status: e.status.clone(),
            });
        }
    }

    fn stop(&mut self, id: JobId, reason: StopReason) {
        let Some(e) = self.jobs.get_mut(&id) else { return };
        if let Some(c) = &e.cancel {
            e.stop = Some(reason);
            c.cancel();
            return; // finish() completes the transition
        }
        match reason {
            StopReason::Pause if matches!(e.status.state, JobState::Queued) => {
                e.status.state = JobState::Paused;
                e.retry_at = None;
                self.persist_and_emit(id);
            }
            StopReason::Cancel if !e.status.state.is_finished() => {
                let temp = paths::job_temp_dir(&e.spec.output_dir, id);
                tokio::spawn(async move { worker::cleanup_temp(&temp).await });
                e.status.state = JobState::Cancelled;
                e.status.finished_at = Some(now_ts());
                e.retry_at = None;
                self.persist_and_emit(id);
            }
            StopReason::Remove => {
                if !e.status.state.is_finished() {
                    let temp = paths::job_temp_dir(&e.spec.output_dir, id);
                    tokio::spawn(async move { worker::cleanup_temp(&temp).await });
                }
                self.remove_entry(id);
            }
            _ => {}
        }
    }

    fn resume(&mut self, id: JobId) {
        if let Some(e) = self.jobs.get_mut(&id)
            && e.status.state == JobState::Paused
        {
            e.status.state = JobState::Queued;
            e.status.notice = None;
            self.persist_and_emit(id);
            self.schedule();
        }
    }

    fn retry(&mut self, id: JobId) {
        if let Some(e) = self.jobs.get_mut(&id)
            && matches!(e.status.state, JobState::Failed | JobState::Cancelled)
        {
            e.status.state = JobState::Queued;
            e.status.error = None;
            e.status.notice = None;
            e.status.attempts = 0;
            e.status.finished_at = None;
            e.status.progress = Progress::default();
            e.retry_at = None;
            self.persist_and_emit(id);
            self.schedule();
        }
    }

    fn remove_entry(&mut self, id: JobId) {
        if self.jobs.remove(&id).is_some() {
            let _ = self.store.delete_job(id);
            self.sink.send(Event::JobRemoved(id));
        }
    }

    fn move_job(&mut self, id: JobId, to: MoveTo) {
        let mut order: Vec<(JobId, i64)> = self.jobs.iter().map(|(i, e)| (*i, e.position)).collect();
        order.sort_by_key(|(_, p)| *p);
        let Some(idx) = order.iter().position(|(i, _)| *i == id) else {
            return;
        };
        let item = order.remove(idx);
        let new_idx = match to {
            MoveTo::Up => idx.saturating_sub(1),
            MoveTo::Down => (idx + 1).min(order.len()),
            MoveTo::Top => 0,
            MoveTo::Bottom => order.len(),
        };
        order.insert(new_idx, item);
        let mut changed = Vec::new();
        for (n, (jid, _)) in order.iter().enumerate() {
            let pos = n as i64 + 1;
            if let Some(e) = self.jobs.get_mut(jid)
                && e.position != pos
            {
                e.position = pos;
                let _ = self.store.set_position(*jid, pos);
                changed.push((*jid, pos));
            }
        }
        if !changed.is_empty() {
            self.sink.send(Event::Reordered(changed));
        }
    }

    // ---- settings / components / misc ----------------------------------------

    fn set_settings(&mut self, mut s: Settings) {
        s.normalize();
        let policy_changed = s.allow_local_network != self.settings.allow_local_network;
        let limit_changed = s.speed_limit != self.settings.speed_limit;
        self.settings = s;
        if policy_changed {
            match net::client(self.policy()) {
                Ok(c) => self.client = c,
                Err(e) => tracing::error!("HTTP client rebuild failed: {e}"),
            }
        }
        if limit_changed {
            let l = self.limiter.clone();
            let rate = self.settings.speed_limit;
            tokio::spawn(async move { l.set_rate(rate).await });
        }
        match crate::settings_file::save(&self.paths.settings_path, &self.settings) {
            Ok(()) => self
                .sink
                .send(Event::SettingsSaved(Box::new(self.settings.clone()))),
            Err(e) => self
                .sink
                .notice(Level::Error, format!("Settings couldn't be saved: {e}")),
        }
        self.schedule();
    }

    fn check_app_update(&self) {
        let client = self.client.clone();
        let sink = self.sink.clone();
        tokio::spawn(async move {
            let current = env!("CARGO_PKG_VERSION");
            let result = match tools::latest_app_release(&client).await {
                Ok(Some(tag)) if embergrab_core::version::is_newer(&tag, current) => AppUpdate::Available {
                    url: format!("{}/tag/{tag}", tools::APP_RELEASES),
                    version: tag.trim_start_matches('v').to_string(),
                },
                Ok(Some(_)) => AppUpdate::UpToDate,
                Ok(None) => AppUpdate::NoReleases,
                Err(e) => {
                    tracing::info!("EmberGrab update check failed: {e}");
                    AppUpdate::Failed(e.to_string())
                }
            };
            sink.send(Event::AppUpdate(result));
        });
    }

    fn refresh_components(&self, check_latest: bool) {
        let tools_dir = self.paths.tools_dir.clone();
        let client = self.client.clone();
        let sink = self.sink.clone();
        let tx = self.internal_tx.clone();
        tokio::spawn(async move {
            let paths = tools::discover(&tools_dir);
            let _ = tx.send(Internal::ToolsChanged(paths.clone()));
            let mut report = tools::report(&paths, &tools_dir).await;
            if check_latest {
                for info in report.iter_mut().filter(|i| i.installed()) {
                    match tools::latest_version(&client, info.component).await {
                        Ok(v) => info.latest = Some(v),
                        Err(e) => tracing::info!("update check for {} failed: {e}", info.component.name()),
                    }
                }
            }
            sink.send(Event::Components(report));
        });
    }

    fn install(&mut self, component: Component) {
        if self.install.is_some() {
            self.sink.notice(
                Level::Warning,
                "Another component is being installed. Please wait.",
            );
            return;
        }
        let busy = self.jobs.values().any(|e| e.cancel.is_some());
        if busy {
            self.sink.notice(
                Level::Warning,
                "Pause or finish active downloads before installing or updating components.",
            );
            self.sink.send(Event::InstallFinished {
                component,
                result: Err("downloads are running".into()),
            });
            return;
        }
        let cancel = CancellationToken::new();
        self.install = Some((component, cancel.clone()));
        let client = self.client.clone();
        let tools_dir = self.paths.tools_dir.clone();
        let sink = self.sink.clone();
        let tx = self.internal_tx.clone();
        tokio::spawn(async move {
            let psink = sink.clone();
            let progress = move |downloaded: u64, total: Option<u64>| {
                psink.send(Event::InstallProgress {
                    component,
                    downloaded,
                    total,
                });
            };
            let res = tools::install(&client, &tools_dir, component, &cancel, &progress).await;
            match &res {
                Ok(p) => tracing::info!("installed {} at {}", component.name(), p.display()),
                Err(e) => tracing::warn!("installing {} failed: {e}", component.name()),
            }
            sink.send(Event::InstallFinished {
                component,
                result: res.map(|_| ()).map_err(|e| e.to_string()),
            });
            let _ = tx.send(Internal::InstallDone);
        });
    }

    fn thumbnail(&mut self, url: String) {
        if !self.thumbs_inflight.insert(url.clone()) {
            return;
        }
        let Ok(parsed) = url::Url::parse(&url) else {
            self.sink.send(Event::Thumbnail { url, image: None });
            return;
        };
        if embergrab_core::url_policy::check_url(&parsed, self.policy()).is_err() {
            self.sink.send(Event::Thumbnail { url, image: None });
            return;
        }
        let client = self.client.clone();
        let dir = self.paths.thumb_cache_dir.clone();
        let sink = self.sink.clone();
        tokio::spawn(async move {
            let image = match thumbs::fetch(&client, &dir, &url).await {
                Ok(t) => Some(Arc::new(t)),
                Err(e) => {
                    tracing::debug!("thumbnail {url}: {e}");
                    None
                }
            };
            sink.send(Event::Thumbnail { url, image });
        });
    }

    fn query_history(&self, f: HistoryFilter) {
        let store = self.store.clone();
        let sink = self.sink.clone();
        tokio::spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                let entries = store.query_history(&f)?;
                let sources = store.history_sources()?;
                Ok::<_, crate::store::StoreError>((entries, sources))
            })
            .await;
            match res {
                Ok(Ok((entries, sources))) => sink.send(Event::History { entries, sources }),
                Ok(Err(e)) => sink.notice(Level::Error, format!("History couldn't be loaded: {e}")),
                Err(e) => sink.notice(Level::Error, format!("History couldn't be loaded: {e}")),
            }
        });
    }
}

fn history_entry(spec: &JobSpec, status: &JobStatus) -> HistoryEntry {
    HistoryEntry {
        id: 0,
        title: spec.title.clone(),
        url: spec.url.clone(),
        source: spec.source_name.clone(),
        dedupe_key: spec.dedupe_key.clone(),
        file_path: status.output.clone(),
        file_size: status.file_size,
        format: spec.format_label(),
        status: status.state.as_str().into(),
        error: status.error.as_ref().map(|f| f.user_message().to_string()),
        finished_at: status.finished_at.unwrap_or_else(now_ts),
    }
}
