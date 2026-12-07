//! External components: yt-dlp (extraction), FFmpeg/FFprobe (merge, convert,
//! validate) and Deno (JavaScript runtime yt-dlp needs for YouTube).
//!
//! EmberGrab looks for components in its own managed folder first, then on
//! `PATH`. It can install/update them — only when the user asks — from fixed
//! official GitHub release URLs, verifying the SHA-256 published alongside each
//! release. Archives are never extracted wholesale: only the expected
//! executables are written, to fixed names (no zip-slip).

use crate::process;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Component {
    YtDlp,
    Ffmpeg,
    Deno,
}

impl Component {
    pub const ALL: [Component; 3] = [Self::YtDlp, Self::Ffmpeg, Self::Deno];

    pub fn name(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "FFmpeg",
            Self::Deno => "Deno",
        }
    }
    pub fn purpose(self) -> &'static str {
        match self {
            Self::YtDlp => "Extracts media from websites (required for everything except direct file links).",
            Self::Ffmpeg => "Merges, converts and checks media (required for most downloads).",
            Self::Deno => "JavaScript runtime that yt-dlp needs for full YouTube support.",
        }
    }
    pub fn licence(self) -> &'static str {
        match self {
            Self::YtDlp => "Unlicense (public domain)",
            Self::Ffmpeg => "GPL-3.0 build (BtbN FFmpeg-Builds)",
            Self::Deno => "MIT",
        }
    }
    fn dir_name(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "ffmpeg",
            Self::Deno => "deno",
        }
    }
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Resolved executable locations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolPaths {
    pub yt_dlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub deno: Option<PathBuf>,
}

impl ToolPaths {
    pub fn ffmpeg_dir(&self) -> Option<&Path> {
        self.ffmpeg.as_deref().and_then(Path::parent)
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

fn locate(tools_dir: &Path, component: Component, bin: &str) -> (Option<PathBuf>, bool) {
    let managed = tools_dir.join(component.dir_name()).join(exe(bin));
    if managed.is_file() {
        return (Some(managed), true);
    }
    (find_on_path(&exe(bin)), false)
}

/// Finds all components (managed folder first, then PATH).
pub fn discover(tools_dir: &Path) -> ToolPaths {
    let (yt_dlp, _) = locate(tools_dir, Component::YtDlp, "yt-dlp");
    let (ffmpeg, managed_ff) = locate(tools_dir, Component::Ffmpeg, "ffmpeg");
    // ffprobe must come from the same place as ffmpeg when managed.
    let ffprobe = if managed_ff {
        Some(tools_dir.join("ffmpeg").join(exe("ffprobe"))).filter(|p| p.is_file())
    } else {
        ffmpeg
            .as_ref()
            .and_then(|f| f.parent())
            .map(|d| d.join(exe("ffprobe")))
            .filter(|p| p.is_file())
            .or_else(|| find_on_path(&exe("ffprobe")))
    };
    let (deno, _) = locate(tools_dir, Component::Deno, "deno");
    ToolPaths {
        yt_dlp,
        ffmpeg,
        ffprobe,
        deno,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentInfo {
    pub component: Component,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    /// Installed in EmberGrab's own folder (vs. found on PATH).
    pub managed: bool,
    /// Latest available version, when an update check ran.
    pub latest: Option<String>,
    pub error: Option<String>,
}

impl ComponentInfo {
    pub fn installed(&self) -> bool {
        self.path.is_some() && self.error.is_none()
    }
    pub fn update_available(&self) -> bool {
        match (&self.version, &self.latest) {
            (Some(v), Some(l)) => !versions_match(self.component, v, l),
            _ => false,
        }
    }
}

fn versions_match(c: Component, installed: &str, latest: &str) -> bool {
    match c {
        Component::YtDlp => installed.trim() == latest.trim(),
        Component::Deno => installed.trim_start_matches('v') == latest.trim_start_matches('v'),
        // BtbN release builds: compare the "nX.Y" series.
        Component::Ffmpeg => ffmpeg_series(installed).is_some_and(|i| Some(i) >= ffmpeg_series(latest)),
    }
}

fn ffmpeg_series(v: &str) -> Option<(u32, u32)> {
    let v = v.trim_start_matches('n');
    let mut it = v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty());
    Some((
        it.next()?.parse().ok()?,
        it.next().and_then(|m| m.parse().ok()).unwrap_or(0),
    ))
}

/// Queries the version of one component.
pub async fn version_of(component: Component, paths: &ToolPaths, tools_dir: &Path) -> ComponentInfo {
    let (path, args): (Option<&PathBuf>, &[&str]) = match component {
        Component::YtDlp => (paths.yt_dlp.as_ref(), &["--version"]),
        Component::Ffmpeg => (paths.ffmpeg.as_ref(), &["-hide_banner", "-version"]),
        Component::Deno => (paths.deno.as_ref(), &["--version"]),
    };
    let mut info = ComponentInfo {
        component,
        path: path.cloned(),
        version: None,
        managed: false,
        latest: None,
        error: None,
    };
    let Some(path) = path else { return info };
    info.managed = path.starts_with(tools_dir);
    if component == Component::Ffmpeg && paths.ffprobe.is_none() {
        info.error = Some("ffprobe was not found next to ffmpeg".into());
    }
    match process::run_capture(process::command(path, args), Duration::from_secs(30)).await {
        Ok(out) if out.status.success() => {
            let first = out.stdout.lines().next().unwrap_or("").trim().to_string();
            info.version = Some(match component {
                Component::YtDlp => first,
                // "ffmpeg version n8.0-21-g… Copyright …" → "n8.0-21-g…"
                Component::Ffmpeg => first.split_whitespace().nth(2).unwrap_or(&first).to_string(),
                // "deno 2.6.0 (stable, release, x86_64-pc-windows-msvc)" → "2.6.0"
                Component::Deno => first.split_whitespace().nth(1).unwrap_or(&first).to_string(),
            });
        }
        Ok(out) => {
            info.error = Some(format!(
                "exited with {}: {}",
                out.status,
                out.stderr.lines().last().unwrap_or("")
            ))
        }
        Err(e) => info.error = Some(e.to_string()),
    }
    info
}

pub async fn report(paths: &ToolPaths, tools_dir: &Path) -> Vec<ComponentInfo> {
    let (a, b, c) = tokio::join!(
        version_of(Component::YtDlp, paths, tools_dir),
        version_of(Component::Ffmpeg, paths, tools_dir),
        version_of(Component::Deno, paths, tools_dir)
    );
    vec![a, b, c]
}

// ---------------------------------------------------------------------------
// Installation
// ---------------------------------------------------------------------------

const YTDLP_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";
const DENO_BASE: &str = "https://github.com/denoland/deno/releases/latest/download/";
const DENO_ASSET: &str = "deno-x86_64-pc-windows-msvc.zip";
const FFMPEG_BASE: &str = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/";
/// Hard cap on any component download.
const MAX_DOWNLOAD: u64 = 400 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error(
        "automatic installation is only available on 64-bit Windows; install {0} with your package manager"
    )]
    Unsupported(&'static str),
    #[error("network error: {0}")]
    Network(String),
    #[error("checksum mismatch — the download was rejected")]
    Checksum,
    #[error("the release checksum list didn't contain {0}")]
    NoChecksum(String),
    #[error("unexpected download host {0}")]
    Host(String),
    #[error("archive error: {0}")]
    Archive(String),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("cancelled")]
    Cancelled,
}

fn allowed_host(url: &reqwest::Url) -> bool {
    let h = url.host_str().unwrap_or("");
    url.scheme() == "https" && (h == "github.com" || h.ends_with(".githubusercontent.com"))
}

async fn fetch_text(client: &reqwest::Client, url: &str) -> Result<String, InstallError> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| InstallError::Network(e.to_string()))?;
    if !allowed_host(resp.url()) {
        return Err(InstallError::Host(resp.url().host_str().unwrap_or("").into()));
    }
    let resp = resp
        .error_for_status()
        .map_err(|e| InstallError::Network(e.to_string()))?;
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| InstallError::Network(e.to_string()))?;
    if bytes.len() > 1024 * 1024 {
        return Err(InstallError::Network("checksum file unexpectedly large".into()));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Finds the SHA-256 for `asset` in a checksum file. Handles `sha256sum`
/// format (`<hex>  name`), BSD-style `*name`, and PowerShell `Get-FileHash`
/// tables. Falls back to the only hash in a single-asset file.
pub fn find_sha256(text: &str, asset: &str) -> Option<String> {
    let is_hash = |t: &str| t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit());
    for line in text.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let names_asset = tokens.iter().any(|t| {
            let t = t.trim_start_matches('*');
            t == asset || t.ends_with(&format!("/{asset}")) || t.ends_with(&format!("\\{asset}"))
        });
        if names_asset && let Some(h) = tokens.iter().find(|t| is_hash(t)) {
            return Some(h.to_ascii_lowercase());
        }
    }
    let all: Vec<&str> = text.split_whitespace().filter(|t| is_hash(t)).collect();
    (all.len() == 1).then(|| all[0].to_ascii_lowercase())
}

/// Picks the newest release-branch GPL build from BtbN's checksum list.
pub fn pick_ffmpeg_asset(checksums: &str) -> Option<String> {
    let mut best: Option<((u32, u32), String)> = None;
    for name in checksums.split_whitespace() {
        let n = name.trim_start_matches('*');
        let Some(rest) = n.strip_prefix("ffmpeg-n") else {
            continue;
        };
        if !n.ends_with(".zip") || !n.contains("-latest-win64-gpl-") || n.contains("shared") {
            continue;
        }
        let Some(series) = ffmpeg_series(rest) else {
            continue;
        };
        if best.as_ref().is_none_or(|(b, _)| series > *b) {
            best = Some((series, n.to_string()));
        }
    }
    best.map(|(_, n)| n)
}

/// Latest available version tag (no API token needed: follows the
/// `releases/latest` redirect).
pub async fn latest_version(client: &reqwest::Client, component: Component) -> Result<String, InstallError> {
    match component {
        Component::Ffmpeg => {
            let sums = fetch_text(client, &format!("{FFMPEG_BASE}checksums.sha256")).await?;
            let asset =
                pick_ffmpeg_asset(&sums).ok_or_else(|| InstallError::NoChecksum("FFmpeg build".into()))?;
            // "ffmpeg-n8.0-latest-…" → "n8.0"
            Ok(asset
                .trim_start_matches("ffmpeg-")
                .split('-')
                .next()
                .unwrap_or("")
                .to_string())
        }
        Component::YtDlp | Component::Deno => {
            let url = match component {
                Component::YtDlp => "https://github.com/yt-dlp/yt-dlp/releases/latest",
                _ => "https://github.com/denoland/deno/releases/latest",
            };
            let resp = client
                .head(url)
                .send()
                .await
                .map_err(|e| InstallError::Network(e.to_string()))?;
            let final_url = resp.url().clone();
            if !allowed_host(&final_url) {
                return Err(InstallError::Host(final_url.host_str().unwrap_or("").into()));
            }
            let tag = final_url
                .path_segments()
                .and_then(|mut s| s.next_back())
                .unwrap_or("")
                .to_string();
            if tag.is_empty() || tag == "latest" {
                return Err(InstallError::Network(
                    "could not determine the latest release".into(),
                ));
            }
            Ok(tag)
        }
    }
}

/// EmberGrab's own releases page.
pub const APP_RELEASES: &str = "https://github.com/Domin-Studio/EmberGrab/releases";

/// The tag of EmberGrab's latest published release, or `None` if there is
/// none yet. Uses the same `releases/latest` redirect as the components.
pub async fn latest_app_release(client: &reqwest::Client) -> Result<Option<String>, InstallError> {
    let resp = client
        .head(format!("{APP_RELEASES}/latest"))
        .send()
        .await
        .map_err(|e| InstallError::Network(e.to_string()))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let final_url = resp.url().clone();
    if !allowed_host(&final_url) {
        return Err(InstallError::Host(final_url.host_str().unwrap_or("").into()));
    }
    let tag = final_url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("");
    // Without any release GitHub may land on the releases list instead.
    if tag.is_empty() || tag == "latest" || tag == "releases" {
        return Ok(None);
    }
    Ok(Some(tag.to_string()))
}

/// Streams `url` to `dest`, hashing as it goes. Returns the hex SHA-256.
async fn download_file(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    cancel: &CancellationToken,
    progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
) -> Result<String, InstallError> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| InstallError::Network(e.to_string()))?;
    if !allowed_host(resp.url()) {
        return Err(InstallError::Host(resp.url().host_str().unwrap_or("").into()));
    }
    let resp = resp
        .error_for_status()
        .map_err(|e| InstallError::Network(e.to_string()))?;
    let total = resp.content_length();
    if total.is_some_and(|t| t > MAX_DOWNLOAD) {
        return Err(InstallError::Network("download is unexpectedly large".into()));
    }
    let mut file = tokio::fs::File::create(dest).await?;
    let mut hasher = Sha256::new();
    let mut done: u64 = 0;
    let mut stream = resp.bytes_stream();
    let mut last_report = std::time::Instant::now();
    loop {
        let chunk = tokio::select! {
            _ = cancel.cancelled() => return Err(InstallError::Cancelled),
            c = stream.next() => c,
        };
        let Some(chunk) = chunk else { break };
        let chunk = chunk.map_err(|e| InstallError::Network(e.to_string()))?;
        done += chunk.len() as u64;
        if done > MAX_DOWNLOAD {
            return Err(InstallError::Network("download is unexpectedly large".into()));
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        if last_report.elapsed() > Duration::from_millis(200) {
            progress(done, total);
            last_report = std::time::Instant::now();
        }
    }
    file.flush().await?;
    file.sync_all().await?;
    progress(done, total);
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Extracts specific entries (matched by suffix) from a zip into `out_dir`
/// under fixed file names.
fn extract_entries(zip_path: &Path, wanted: &[(&str, &str)], out_dir: &Path) -> Result<(), InstallError> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| InstallError::Archive(e.to_string()))?;
    for (suffix, out_name) in wanted {
        let idx = (0..archive.len())
            .find(|i| {
                archive.name_for_index(*i).and_then(|r| r.ok()).is_some_and(|n| {
                    let n = n.replace('\\', "/");
                    n == *suffix || n.ends_with(&format!("/{suffix}"))
                })
            })
            .ok_or_else(|| InstallError::Archive(format!("{suffix} not found in archive")))?;
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| InstallError::Archive(e.to_string()))?;
        if entry.size() > MAX_DOWNLOAD {
            return Err(InstallError::Archive("entry too large".into()));
        }
        let mut out = std::fs::File::create(out_dir.join(out_name))?;
        std::io::copy(&mut (&mut entry).take(MAX_DOWNLOAD), &mut out)?;
        out.sync_all()?;
    }
    Ok(())
}

use std::io::Read as _;

/// Downloads, verifies and installs a component into `tools_dir`. The
/// previous installation is kept until the new one is fully verified.
pub async fn install(
    client: &reqwest::Client,
    tools_dir: &Path,
    component: Component,
    cancel: &CancellationToken,
    progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
) -> Result<PathBuf, InstallError> {
    if !(cfg!(windows) && cfg!(target_arch = "x86_64")) {
        return Err(InstallError::Unsupported(component.name()));
    }
    tokio::fs::create_dir_all(tools_dir).await?;
    let staging = tools_dir.join(format!(".staging-{}", component.dir_name()));
    if staging.exists() {
        tokio::fs::remove_dir_all(&staging).await?;
    }
    tokio::fs::create_dir_all(&staging).await?;

    let result = async {
        match component {
            Component::YtDlp => {
                let sums = fetch_text(client, &format!("{YTDLP_BASE}SHA2-256SUMS")).await?;
                let expected = find_sha256(&sums, "yt-dlp.exe")
                    .ok_or_else(|| InstallError::NoChecksum("yt-dlp.exe".into()))?;
                let got = download_file(
                    client,
                    &format!("{YTDLP_BASE}yt-dlp.exe"),
                    &staging.join("yt-dlp.exe"),
                    cancel,
                    progress,
                )
                .await?;
                if got != expected {
                    return Err(InstallError::Checksum);
                }
            }
            Component::Deno => {
                let sums = fetch_text(client, &format!("{DENO_BASE}{DENO_ASSET}.sha256sum")).await?;
                let expected = find_sha256(&sums, DENO_ASSET)
                    .ok_or_else(|| InstallError::NoChecksum(DENO_ASSET.into()))?;
                let zip_path = staging.join("deno.zip");
                let got = download_file(
                    client,
                    &format!("{DENO_BASE}{DENO_ASSET}"),
                    &zip_path,
                    cancel,
                    progress,
                )
                .await?;
                if got != expected {
                    return Err(InstallError::Checksum);
                }
                let (z, s) = (zip_path.clone(), staging.clone());
                tokio::task::spawn_blocking(move || extract_entries(&z, &[("deno.exe", "deno.exe")], &s))
                    .await
                    .map_err(|e| InstallError::Archive(e.to_string()))??;
                tokio::fs::remove_file(&zip_path).await?;
            }
            Component::Ffmpeg => {
                let sums = fetch_text(client, &format!("{FFMPEG_BASE}checksums.sha256")).await?;
                let asset = pick_ffmpeg_asset(&sums)
                    .ok_or_else(|| InstallError::NoChecksum("FFmpeg build".into()))?;
                let expected =
                    find_sha256(&sums, &asset).ok_or_else(|| InstallError::NoChecksum(asset.clone()))?;
                let zip_path = staging.join("ffmpeg.zip");
                let got = download_file(
                    client,
                    &format!("{FFMPEG_BASE}{asset}"),
                    &zip_path,
                    cancel,
                    progress,
                )
                .await?;
                if got != expected {
                    return Err(InstallError::Checksum);
                }
                let (z, s) = (zip_path.clone(), staging.clone());
                tokio::task::spawn_blocking(move || {
                    extract_entries(
                        &z,
                        &[
                            ("bin/ffmpeg.exe", "ffmpeg.exe"),
                            ("bin/ffprobe.exe", "ffprobe.exe"),
                            ("LICENSE.txt", "LICENSE.txt"),
                        ],
                        &s,
                    )
                })
                .await
                .map_err(|e| InstallError::Archive(e.to_string()))??;
                tokio::fs::remove_file(&zip_path).await?;
            }
        }
        Ok::<(), InstallError>(())
    }
    .await;

    if let Err(e) = result {
        let _ = tokio::fs::remove_dir_all(&staging).await;
        return Err(e);
    }

    // Swap staging into place, keeping the old copy until the rename succeeds.
    let final_dir = tools_dir.join(component.dir_name());
    let old = tools_dir.join(format!(".old-{}", component.dir_name()));
    if old.exists() {
        let _ = tokio::fs::remove_dir_all(&old).await;
    }
    if final_dir.exists() {
        tokio::fs::rename(&final_dir, &old).await?;
    }
    if let Err(e) = tokio::fs::rename(&staging, &final_dir).await {
        if old.exists() {
            let _ = tokio::fs::rename(&old, &final_dir).await;
        }
        return Err(e.into());
    }
    let _ = tokio::fs::remove_dir_all(&old).await;
    let bin = match component {
        Component::YtDlp => "yt-dlp",
        Component::Ffmpeg => "ffmpeg",
        Component::Deno => "deno",
    };
    Ok(final_dir.join(exe(bin)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_formats() {
        let h = "a".repeat(64);
        let g = "B".repeat(64);
        assert_eq!(
            find_sha256(&format!("{g}  yt-dlp\n{h}  yt-dlp.exe\n"), "yt-dlp.exe"),
            Some(h.clone())
        );
        assert_eq!(
            find_sha256(&format!("{h} *yt-dlp.exe"), "yt-dlp.exe"),
            Some(h.clone())
        );
        // Must not confuse "yt-dlp.exe" with "yt-dlp_x86.exe"
        assert_eq!(
            find_sha256(&format!("{g}  yt-dlp_x86.exe\n{h}  yt-dlp.exe"), "yt-dlp.exe"),
            Some(h.clone())
        );
        // PowerShell Get-FileHash table (deno)
        let ps = format!(
            "\nAlgorithm       Hash                                                                   Path\n---------       ----                                                                   ----\nSHA256          {g}       D:\\a\\deno\\deno\\target\\release\\deno-x86_64-pc-windows-msvc.zip\n"
        );
        assert_eq!(find_sha256(&ps, DENO_ASSET), Some(g.to_ascii_lowercase()));
        assert_eq!(find_sha256("nothing here", "x"), None);
        assert_eq!(find_sha256(&format!("{h} a\n{g} b"), "c"), None);
    }

    #[test]
    fn picks_newest_ffmpeg_release_build() {
        let h = "0".repeat(64);
        let list = format!(
            "{h}  ffmpeg-master-latest-win64-gpl.zip\n{h}  ffmpeg-n7.1-latest-win64-gpl-7.1.zip\n{h}  ffmpeg-n8.0-latest-win64-gpl-8.0.zip\n{h}  ffmpeg-n8.0-latest-win64-gpl-shared-8.0.zip\n{h}  ffmpeg-n8.0-latest-win64-lgpl-8.0.zip\n{h}  ffmpeg-n8.0-latest-linux64-gpl-8.0.tar.xz\n"
        );
        assert_eq!(
            pick_ffmpeg_asset(&list).as_deref(),
            Some("ffmpeg-n8.0-latest-win64-gpl-8.0.zip")
        );
    }

    #[test]
    fn version_comparison() {
        assert!(versions_match(Component::YtDlp, "2026.11.30", "2026.11.30"));
        assert!(!versions_match(Component::YtDlp, "2026.10.01", "2026.11.30"));
        assert!(versions_match(Component::Deno, "2.6.0", "v2.6.0"));
        assert!(versions_match(
            Component::Ffmpeg,
            "n8.0-21-g1234-20261201",
            "n8.0"
        ));
        assert!(!versions_match(Component::Ffmpeg, "n7.1-3-gabc", "n8.0"));
        // A newer non-managed FFmpeg (e.g. gyan 9.0) counts as up to date.
        assert!(versions_match(
            Component::Ffmpeg,
            "9.0.2-full_build-www.gyan.dev",
            "n8.0"
        ));
    }

    #[test]
    fn host_allowlist() {
        let ok = |s: &str| allowed_host(&reqwest::Url::parse(s).expect("url"));
        assert!(ok(
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
        ));
        assert!(ok("https://release-assets.githubusercontent.com/x"));
        assert!(!ok("http://github.com/x"));
        assert!(!ok("https://github.com.evil.example/x"));
        assert!(!ok("https://evilgithubusercontent.com/x"));
    }

    #[test]
    fn zip_extraction_is_targeted() {
        let dir = tempfile::tempdir().expect("tmp");
        let zip_path = dir.path().join("a.zip");
        {
            let f = std::fs::File::create(&zip_path).expect("create");
            let mut w = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            w.start_file("../../evil.exe", opts).expect("start");
            std::io::Write::write_all(&mut w, b"evil").expect("write");
            w.start_file("ffmpeg-n8.0/bin/ffmpeg.exe", opts).expect("start");
            std::io::Write::write_all(&mut w, b"ff").expect("write");
            w.finish().expect("finish");
        }
        let out = dir.path().join("out");
        std::fs::create_dir(&out).expect("mkdir");
        extract_entries(&zip_path, &[("bin/ffmpeg.exe", "ffmpeg.exe")], &out).expect("extract");
        assert_eq!(std::fs::read(out.join("ffmpeg.exe")).expect("read"), b"ff");
        assert!(!dir.path().join("evil.exe").exists());
        assert!(extract_entries(&zip_path, &[("bin/missing.exe", "x.exe")], &out).is_err());
    }

    #[test]
    fn discover_prefers_managed() {
        let dir = tempfile::tempdir().expect("tmp");
        let d = dir.path().join("yt-dlp");
        std::fs::create_dir_all(&d).expect("mkdir");
        std::fs::write(d.join(exe("yt-dlp")), b"x").expect("write");
        let p = discover(dir.path());
        assert_eq!(p.yt_dlp, Some(d.join(exe("yt-dlp"))));
    }
}
