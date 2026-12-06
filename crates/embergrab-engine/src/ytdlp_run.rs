//! Running yt-dlp: analysis and downloads.

use crate::job::{Phase, Progress};
use crate::process::{self, ManagedChild};
use embergrab_core::errors::{ErrorKind, Failure, classify_ytdlp};
use embergrab_core::media::Analysis;
use embergrab_core::ytdlp::{self, DownloadArgs, EngineEnv, OutputLine, ProgressLine};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncBufReadExt;
use tokio_util::sync::CancellationToken;

pub const ANALYSIS_TIMEOUT: Duration = Duration::from_secs(120);

pub async fn analyse(
    yt_dlp: &Path,
    env: &EngineEnv<'_>,
    url: &str,
    single_item: bool,
    cancel: &CancellationToken,
) -> Result<Analysis, Failure> {
    let args = ytdlp::analysis_args(url, env, single_item);
    let cmd = process::command(yt_dlp, &args);
    let out = match process::run_capture_cancellable(cmd, ANALYSIS_TIMEOUT, cancel).await {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
            return Err(Failure::new(ErrorKind::Cancelled, "cancelled"));
        }
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
            return Err(Failure::new(
                ErrorKind::Timeout,
                "analysis took longer than 2 minutes",
            ));
        }
        Err(e) => {
            return Err(Failure::new(
                ErrorKind::MissingEngine,
                format!("could not run yt-dlp: {e}"),
            ));
        }
    };
    if !out.status.success() || out.stdout.trim().is_empty() {
        return Err(classify_ytdlp(&out.stderr));
    }
    ytdlp::parse_analysis(&out.stdout).map_err(|e| Failure::new(ErrorKind::Unknown, e.to_string()))
}

/// Folds per-stream yt-dlp progress (video, then audio, …) into one overall figure.
#[derive(Debug, Clone)]
pub struct ProgressAggregator {
    parts: u8,
    part: u8,
    done_bytes: u64,
    last_part_bytes: u64,
    expected_total: Option<u64>,
}

impl ProgressAggregator {
    pub fn new(parts: u8, expected_total: Option<u64>) -> Self {
        Self {
            parts: parts.max(1),
            part: 1,
            done_bytes: 0,
            last_part_bytes: 0,
            expected_total,
        }
    }

    pub fn update(&mut self, p: &ProgressLine) -> Progress {
        let downloaded_part = p.downloaded.unwrap_or(0);
        let part_total = p.total.or(p.total_estimate);
        if p.status == "finished" {
            let size = part_total.unwrap_or(downloaded_part).max(downloaded_part);
            self.done_bytes += size;
            self.last_part_bytes = 0;
            if self.part < self.parts {
                self.part += 1;
            }
            return self.snapshot(0, None, 0.0, None);
        }
        // A new part started without a "finished" line (e.g. already-downloaded part skipped).
        if downloaded_part + 1024 * 1024 < self.last_part_bytes && self.part < self.parts {
            self.done_bytes += self.last_part_bytes;
            self.part += 1;
        }
        self.last_part_bytes = downloaded_part;
        self.snapshot(downloaded_part, part_total, p.speed.unwrap_or(0.0), p.eta)
    }

    fn snapshot(&self, part_bytes: u64, part_total: Option<u64>, speed: f64, eta: Option<f64>) -> Progress {
        let downloaded = self.done_bytes + part_bytes;
        let total = match (self.expected_total, part_total) {
            (Some(e), _) if e >= downloaded => Some(e),
            (_, Some(pt)) if self.part == self.parts => Some(self.done_bytes + pt),
            _ => None,
        };
        let eta = match total {
            Some(t) if speed > 0.0 && self.expected_total.is_some() => {
                Some(t.saturating_sub(downloaded) as f64 / speed)
            }
            _ => eta,
        };
        Progress {
            phase: Phase::Downloading {
                part: self.part,
                parts: self.parts,
            },
            downloaded,
            total,
            speed,
            eta,
            fraction: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct YtDlpOutcome {
    /// Final file path as printed by yt-dlp (may be absent; caller scans the dir).
    pub file: Option<PathBuf>,
}

pub enum YtEvent {
    Progress(Progress),
    Phase(Phase),
}

pub async fn download(
    yt_dlp: &Path,
    env: &EngineEnv<'_>,
    args: &DownloadArgs<'_>,
    parts: u8,
    expected_total: Option<u64>,
    cancel: &CancellationToken,
    mut on_event: impl FnMut(YtEvent),
) -> Result<YtDlpOutcome, Failure> {
    let argv = ytdlp::download_args(args, env);
    tracing::debug!(?argv, "starting yt-dlp");
    let cmd = process::command(yt_dlp, &argv);
    let mut mc = ManagedChild::spawn(cmd)
        .map_err(|e| Failure::new(ErrorKind::MissingEngine, format!("could not run yt-dlp: {e}")))?;
    let stdout = mc
        .child
        .stdout
        .take()
        .ok_or_else(|| Failure::new(ErrorKind::Unknown, "no stdout"))?;
    let stderr = mc
        .child
        .stderr
        .take()
        .ok_or_else(|| Failure::new(ErrorKind::Unknown, "no stderr"))?;

    let err_task = tokio::spawn(async move {
        let mut lines = tokio::io::BufReader::new(stderr).lines();
        let mut tail: VecDeque<String> = VecDeque::new();
        while let Ok(Some(l)) = lines.next_line().await {
            if l.contains("ERROR:") || l.contains("WARNING:") {
                tracing::debug!(target: "yt-dlp", "{l}");
            }
            tail.push_back(l);
            if tail.len() > 200 {
                tail.pop_front();
            }
        }
        tail.into_iter().collect::<Vec<_>>().join("\n")
    });

    let mut agg = ProgressAggregator::new(parts, expected_total);
    let mut outcome = YtDlpOutcome::default();
    let mut lines = tokio::io::BufReader::new(stdout).lines();
    loop {
        let line = tokio::select! {
            _ = cancel.cancelled() => {
                mc.kill_tree().await;
                return Err(Failure::new(ErrorKind::Cancelled, "cancelled"));
            }
            l = lines.next_line() => l,
        };
        match line {
            Ok(Some(l)) => match ytdlp::parse_output_line(&l) {
                OutputLine::Progress(p) => on_event(YtEvent::Progress(agg.update(&p))),
                OutputLine::PostProcess { status, processor } if status == "started" => {
                    let phase = match ytdlp::postprocessor_label(&processor) {
                        "Merging video and audio" => Phase::Merging,
                        _ => Phase::Finishing,
                    };
                    on_event(YtEvent::Phase(phase));
                }
                OutputLine::File(path) => outcome.file = Some(PathBuf::from(path.trim())),
                _ => {}
            },
            _ => break,
        }
    }
    let status = tokio::select! {
        _ = cancel.cancelled() => {
            mc.kill_tree().await;
            return Err(Failure::new(ErrorKind::Cancelled, "cancelled"));
        }
        s = mc.child.wait() => s.map_err(|e| Failure::new(ErrorKind::Unknown, e.to_string()))?,
    };
    let stderr = err_task.await.unwrap_or_default();
    if status.success() {
        Ok(outcome)
    } else {
        Err(classify_ytdlp(&stderr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(status: &str, dl: u64, total: Option<u64>, speed: f64) -> ProgressLine {
        ProgressLine {
            status: status.into(),
            downloaded: Some(dl),
            total,
            total_estimate: None,
            speed: Some(speed),
            eta: Some(5.0),
            fragment_index: None,
            fragment_count: None,
            format_id: None,
        }
    }

    #[test]
    fn aggregates_two_streams() {
        let mut a = ProgressAggregator::new(2, Some(1100));
        let p = a.update(&line("downloading", 500, Some(1000), 100.0));
        assert_eq!((p.downloaded, p.total), (500, Some(1100)));
        assert_eq!(p.phase, Phase::Downloading { part: 1, parts: 2 });
        a.update(&line("finished", 1000, Some(1000), 0.0));
        let p = a.update(&line("downloading", 50, Some(100), 100.0));
        assert_eq!(p.downloaded, 1050);
        assert_eq!(p.phase, Phase::Downloading { part: 2, parts: 2 });
        assert_eq!(p.eta, Some(0.5));
    }

    #[test]
    fn unknown_expected_total_uses_last_part() {
        let mut a = ProgressAggregator::new(2, None);
        let p = a.update(&line("downloading", 10, Some(100), 1.0));
        assert_eq!(p.total, None); // can't know overall size during part 1
        a.update(&line("finished", 100, Some(100), 0.0));
        let p = a.update(&line("downloading", 5, Some(20), 1.0));
        assert_eq!((p.downloaded, p.total), (105, Some(120)));
    }

    #[test]
    fn detects_part_switch_without_finished() {
        let mut a = ProgressAggregator::new(2, None);
        a.update(&line("downloading", 5_000_000, Some(5_000_000), 1.0));
        let p = a.update(&line("downloading", 1000, Some(2000), 1.0));
        assert_eq!(p.phase, Phase::Downloading { part: 2, parts: 2 });
        assert_eq!(p.downloaded, 5_001_000);
    }
}
