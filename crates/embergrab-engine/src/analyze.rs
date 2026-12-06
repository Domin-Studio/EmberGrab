//! URL analysis: validate → identify → probe (native) or extract (yt-dlp).

use crate::native;
use crate::store::HistoryEntry;
use crate::ytdlp_run;
use embergrab_core::errors::{ErrorKind, Failure};
use embergrab_core::media::Analysis;
use embergrab_core::sources::{self, SourceMatch, SupportLevel};
use embergrab_core::url_policy::{self, UrlPolicy};
use embergrab_core::ytdlp::EngineEnv;
use std::path::Path;
use tokio_util::sync::CancellationToken;
use url::Url;

#[derive(Debug, Clone, PartialEq)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    pub level: SupportLevel,
    pub notes: Option<String>,
}

impl SourceInfo {
    pub fn from_match(m: &SourceMatch) -> Self {
        Self {
            id: m.id().into(),
            name: m.name().into(),
            level: m.level(),
            notes: match m {
                SourceMatch::Known(d) => Some(d.notes.to_string()),
                _ => None,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnalysisResult {
    pub url: String,
    pub source: SourceInfo,
    pub analysis: Analysis,
    /// For a video opened from a playlist: the playlist URL.
    pub playlist_hint: Option<String>,
    pub dedupe_key: String,
    pub in_queue: bool,
    pub already_downloaded: Option<HistoryEntry>,
}

/// Duplicate-detection key: a per-media ID where known, else a normalised URL.
pub fn item_key(url: &Url) -> String {
    sources::media_key(url).unwrap_or_else(|| url_policy::dedupe_key(url))
}

pub struct AnalyseCtx<'a> {
    pub client: &'a reqwest::Client,
    pub policy: UrlPolicy,
    pub yt_dlp: Option<&'a Path>,
    pub env: EngineEnv<'a>,
}

/// Analyses one URL. Duplicate information is filled in by the caller.
pub async fn analyse(
    ctx: &AnalyseCtx<'_>,
    input: &str,
    single_item: bool,
    cancel: &CancellationToken,
) -> Result<AnalysisResult, Failure> {
    let url = url_policy::validate(input, ctx.policy)
        .map_err(|e| Failure::new(ErrorKind::InvalidUrl, e.to_string()))?;
    let mut matched = sources::identify(&url);

    if matched == SourceMatch::Direct {
        let probe = tokio::select! {
            _ = cancel.cancelled() => return Err(Failure::new(ErrorKind::Cancelled, "cancelled")),
            p = native::probe(ctx.client, &url) => p?,
        };
        if probe.is_html() {
            // A web page with a media-looking URL — let the extractor try it.
            matched = SourceMatch::Generic;
        } else {
            return Ok(AnalysisResult {
                dedupe_key: item_key(&url),
                url: url.to_string(),
                source: SourceInfo::from_match(&SourceMatch::Direct),
                analysis: Analysis::Media(Box::new(native::media_info(&url, &probe))),
                playlist_hint: None,
                in_queue: false,
                already_downloaded: None,
            });
        }
    }

    let yt_dlp = ctx
        .yt_dlp
        .ok_or_else(|| Failure::new(ErrorKind::MissingEngine, "yt-dlp is not installed"))?;
    if let SourceMatch::Known(def) = matched
        && def.needs_js_runtime
        && ctx.env.deno.is_none()
    {
        tracing::info!(
            "analysing {} without a JavaScript runtime; some formats may be missing",
            def.name
        );
    }
    let analysis = ytdlp_run::analyse(yt_dlp, &ctx.env, url.as_str(), single_item, cancel)
        .await
        .map_err(|mut f| {
            if f.kind == ErrorKind::Unsupported && matches!(matched, SourceMatch::Generic) {
                f.detail = format!("{} ({})", f.detail, url.host_str().unwrap_or(""));
            }
            f
        })?;
    Ok(AnalysisResult {
        dedupe_key: item_key(&url),
        playlist_hint: if single_item {
            sources::playlist_of_video(&url)
        } else {
            None
        },
        url: url.to_string(),
        source: SourceInfo::from_match(&matched),
        analysis,
        in_queue: false,
        already_downloaded: None,
    })
}

// ---------------------------------------------------------------------------
// Building jobs from analysis results (shared by the UI and tests)
// ---------------------------------------------------------------------------

use crate::job::{JobKind, JobSpec};
use embergrab_core::media::{MediaInfo, PlaylistInfo};
use embergrab_core::planner::{self, Plan, Selection};
use embergrab_core::settings::Settings;

/// A job for one analysed item with an exact plan.
pub fn media_job(
    result: &AnalysisResult,
    media: &MediaInfo,
    selection: Selection,
    plan: Plan,
    settings: &Settings,
) -> JobSpec {
    let auto_sub_langs = media
        .subtitles
        .iter()
        .filter(|s| s.auto)
        .map(|s| s.lang.clone())
        .collect();
    JobSpec {
        output_dir: settings.output_dir(selection.kind, None),
        kind: JobKind::Download {
            backend: media.backend,
            duration: media.duration,
            auto_sub_langs,
            subs_fallback_auto: false,
            selection,
            plan,
        },
        url: if media.webpage_url.starts_with("http") {
            media.webpage_url.clone()
        } else {
            result.url.clone()
        },
        title: media.title.clone(),
        source_id: result.source.id.clone(),
        source_name: result.source.name.clone(),
        thumbnail: media.thumbnail.clone(),
        playlist: None,
        number_in_playlist: false,
        dedupe_key: result.dedupe_key.clone(),
    }
}

/// Jobs for the selected playlist entries (1-based `indices`), using a
/// constraint plan since entries aren't analysed one by one.
pub fn playlist_jobs(
    result: &AnalysisResult,
    playlist: &PlaylistInfo,
    indices: &[usize],
    selection: &Selection,
    settings: &Settings,
) -> Vec<JobSpec> {
    let plan = planner::constraint_plan(selection);
    let out_dir = settings.output_dir(selection.kind, Some(&playlist.title));
    playlist
        .entries
        .iter()
        .filter(|e| indices.contains(&e.index))
        .filter_map(|e| {
            let url = Url::parse(&e.url).ok()?;
            url_policy::check_url(
                &url,
                UrlPolicy {
                    allow_local_network: settings.allow_local_network,
                },
            )
            .ok()?;
            Some(JobSpec {
                kind: JobKind::Download {
                    backend: embergrab_core::media::Backend::YtDlp,
                    selection: selection.clone(),
                    plan: plan.clone(),
                    duration: e.duration,
                    auto_sub_langs: Vec::new(),
                    subs_fallback_auto: true,
                },
                dedupe_key: item_key(&url),
                url: e.url.clone(),
                title: e
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("{} #{}", playlist.title, e.index)),
                source_id: result.source.id.clone(),
                source_name: result.source.name.clone(),
                thumbnail: e.thumbnail.clone(),
                output_dir: out_dir.clone(),
                playlist: Some((playlist.title.clone(), e.index)),
                number_in_playlist: settings.number_playlist_items,
            })
        })
        .collect()
}
