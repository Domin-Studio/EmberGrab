//! Download/conversion job model.

use embergrab_core::errors::Failure;
use embergrab_core::media::{AudioFormat, Backend, Container};
use embergrab_core::planner::{Plan, Selection};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub type JobId = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JobState {
    Queued,
    Downloading,
    Processing,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Downloading => "Downloading",
            Self::Processing => "Processing",
            Self::Paused => "Paused",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }
    pub fn is_active(self) -> bool {
        matches!(self, Self::Downloading | Self::Processing)
    }
    pub fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Downloading => "downloading",
            Self::Processing => "processing",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "queued" => Self::Queued,
            "downloading" => Self::Downloading,
            "processing" => Self::Processing,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }
}

/// What a standalone conversion produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConvertTarget {
    Video(Container),
    Audio {
        format: AudioFormat,
        bitrate_kbps: Option<u32>,
    },
}

impl ConvertTarget {
    pub fn label(self) -> String {
        match self {
            Self::Video(c) => c.label().to_string(),
            Self::Audio {
                format,
                bitrate_kbps: Some(k),
            } => format!("{} {k} kbps", format.label()),
            Self::Audio { format, .. } => format.label().to_string(),
        }
    }
}

// Jobs live behind `Arc<JobSpec>`, so the size difference between variants is irrelevant.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JobKind {
    Download {
        backend: Backend,
        selection: Selection,
        plan: Plan,
        /// Known metadata for display and history.
        duration: Option<f64>,
        /// Subtitle languages that are auto-generated (vs. uploaded).
        auto_sub_langs: Vec<String>,
        /// Languages weren't analysed per item (playlists): fetch uploaded subtitles,
        /// falling back to auto-generated ones.
        #[serde(default)]
        subs_fallback_auto: bool,
    },
    Convert {
        input: PathBuf,
        target: ConvertTarget,
    },
}

/// Immutable description of a job (persisted).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobSpec {
    pub kind: JobKind,
    /// Source page URL (or input file path for conversions).
    pub url: String,
    pub title: String,
    pub source_id: String,
    pub source_name: String,
    pub thumbnail: Option<String>,
    pub output_dir: PathBuf,
    /// `Some((playlist title, index))` for playlist items.
    pub playlist: Option<(String, usize)>,
    pub number_in_playlist: bool,
    /// Key for duplicate detection.
    pub dedupe_key: String,
}

impl JobSpec {
    pub fn format_label(&self) -> String {
        match &self.kind {
            JobKind::Download { selection, plan, .. } => {
                use embergrab_core::planner::OutputKind;
                match selection.kind {
                    OutputKind::Audio => match plan.final_ext.as_str() {
                        "" => "Audio".into(),
                        e => e.to_uppercase(),
                    },
                    _ => {
                        let q = plan
                            .video
                            .as_ref()
                            .and_then(|v| v.description.split(" · ").next().map(String::from))
                            .unwrap_or_else(|| selection.video_quality.label());
                        format!("{} · {}", plan.final_ext.to_uppercase(), q)
                    }
                }
            }
            JobKind::Convert { target, .. } => format!("Convert → {}", target.label()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Waiting,
    Starting,
    /// `part` of `parts` streams (e.g. video then audio).
    Downloading {
        part: u8,
        parts: u8,
    },
    Merging,
    Converting,
    Validating,
    Finishing,
}

impl Phase {
    pub fn label(self) -> String {
        match self {
            Self::Waiting => "Waiting".into(),
            Self::Starting => "Starting".into(),
            Self::Downloading { part, parts } if parts > 1 => format!("Downloading stream {part} of {parts}"),
            Self::Downloading { .. } => "Downloading".into(),
            Self::Merging => "Merging".into(),
            Self::Converting => "Converting".into(),
            Self::Validating => "Checking file".into(),
            Self::Finishing => "Finishing".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub phase: Phase,
    pub downloaded: u64,
    pub total: Option<u64>,
    /// Bytes per second.
    pub speed: f64,
    /// Seconds remaining.
    pub eta: Option<f64>,
    /// 0..=1 for phases without byte counts (conversion).
    pub fraction: Option<f32>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            phase: Phase::Waiting,
            downloaded: 0,
            total: None,
            speed: 0.0,
            eta: None,
            fraction: None,
        }
    }
}

impl Progress {
    /// Overall completion 0..=1 if known.
    pub fn fraction(&self) -> Option<f32> {
        if let Some(f) = self.fraction {
            return Some(f.clamp(0.0, 1.0));
        }
        let t = self.total.filter(|t| *t > 0)?;
        Some((self.downloaded as f64 / t as f64).clamp(0.0, 1.0) as f32)
    }
}

/// Mutable status of a job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobStatus {
    pub state: JobState,
    pub progress: Progress,
    pub error: Option<Failure>,
    /// Informational notice (e.g. "server did not allow resume").
    pub notice: Option<String>,
    pub output: Option<PathBuf>,
    pub extra_files: Vec<PathBuf>,
    pub file_size: Option<u64>,
    pub attempts: u32,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

impl JobStatus {
    pub fn new(now: i64) -> Self {
        Self {
            state: JobState::Queued,
            progress: Progress::default(),
            error: None,
            notice: None,
            output: None,
            extra_files: Vec::new(),
            file_size: None,
            attempts: 0,
            created_at: now,
            finished_at: None,
        }
    }
}

/// A job as the UI sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct JobSnapshot {
    pub id: JobId,
    pub position: i64,
    pub spec: std::sync::Arc<JobSpec>,
    pub status: JobStatus,
}

pub fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
