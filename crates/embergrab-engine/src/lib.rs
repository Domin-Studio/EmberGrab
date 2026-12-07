//! EmberGrab engine: download manager, native HTTP downloader, yt-dlp and
//! FFmpeg integration, component management and local storage.
//!
//! The UI talks to the engine exclusively through [`Engine`]: it sends
//! [`Command`]s and drains [`Event`]s. All I/O happens on the engine's own
//! Tokio runtime, so the UI thread never blocks.

pub mod analyze;
pub mod ffmpeg;
pub mod job;
pub mod manager;
pub mod native;
pub mod net;
pub mod paths;
pub mod process;
pub mod settings_file;
pub mod store;
pub mod thumbs;
pub mod tools;
pub mod worker;
pub mod ytdlp_run;

pub use manager::{AppUpdate, Command, Event, Level, MoveTo};

use std::sync::Arc;
use tokio::sync::mpsc;

/// Handle to the running engine.
pub struct Engine {
    tx: mpsc::UnboundedSender<Command>,
    events: std::sync::mpsc::Receiver<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("could not create EmberGrab's data folders: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not open the local database: {0}")]
    Store(#[from] store::StoreError),
}

impl Engine {
    /// Starts the engine on a background thread. `wake` is called whenever new
    /// events are available (the UI uses it to request a repaint).
    pub fn start(paths: paths::AppPaths, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Self, StartError> {
        paths.create_all()?;
        let store = store::Store::open(&paths.db_path)?;
        let settings = settings_file::load(&paths.settings_path);
        let (tx, rx) = mpsc::unbounded_channel();
        let (etx, erx) = std::sync::mpsc::channel();
        let sink = manager::Sink::new(etx, wake);
        let thread = std::thread::Builder::new()
            .name("embergrab-engine".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .max_blocking_threads(8)
                    .thread_name("embergrab-io")
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        tracing::error!("could not start the async runtime: {e}");
                        return;
                    }
                };
                rt.block_on(manager::Manager::new(paths, store, settings, sink).run(rx));
                rt.shutdown_timeout(std::time::Duration::from_secs(2));
            })?;
        Ok(Self {
            tx,
            events: erx,
            thread: Some(thread),
        })
    }

    pub fn send(&self, cmd: Command) {
        if self.tx.send(cmd).is_err() {
            tracing::error!("engine is not running");
        }
    }

    /// Non-blocking: returns the next pending event, if any.
    pub fn try_recv(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// Stops the engine, pausing running downloads so they can resume later.
    pub fn shutdown(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}
