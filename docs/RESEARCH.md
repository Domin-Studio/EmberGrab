# EmberGrab — Research Notes (Phase 1)

Status: initial research, December 2026. This document records the evidence behind
EmberGrab's major decisions. It is deliberately short; details live in
[ARCHITECTURE.md](../ARCHITECTURE.md), [LICENCES.md](../LICENCES.md) and
[SUPPORTED-SOURCES.md](../SUPPORTED-SOURCES.md).

## 1. Problems with existing downloaders

| Tool | Observed problems (sources below) |
|---|---|
| ClipGrab | Breaks several times a year when YouTube changes; pasted links "get stuck" with no feedback; adware-style bundled installers; slow update cadence on Windows. |
| 4K Video Downloader | Sudden YouTube breakage (e.g. Sept 2025 VideoHelp reports); key features (playlists, batch size, subtitles) behind a paid tier; closed engine, so users wait for vendor fixes. |
| yt-dlp | Excellent compatibility, but CLI only; format selection syntax is hard for normal users; needs FFmpeg for merging and, since 2025.11, a JavaScript runtime (Deno) for full YouTube support. |
| JDownloader | Very capable, but Java-based, heavy, cluttered UI, bundled offers in the installer. |
| Stacher / other yt-dlp GUIs | Mostly thin front-ends: show raw format tables or raw logs, little queue persistence, weak error messages ("ERROR: …" dumped verbatim). |
| IDM | Great segmented HTTP engine, but paid, browser-integration-centric, limited site extraction. |

Recurring themes:

1. **Breakage when sites change** — the #1 complaint across every tool. Whoever can update the
   extraction engine fastest wins. Tools with a closed, vendor-maintained engine leave users
   stranded for weeks.
2. **Opaque failures** — "stuck" analysis, no timeout, no explanation of *why* (private video,
   age-gated, geo-blocked, rate-limited).
3. **Confusing quality selection** — format tables listing 40 rows of codecs/bitrates; or the
   opposite, a single "HD" button with no idea what you'll get (codec, size, whether re-encoding
   happens).
4. **Silent re-encoding** — some tools transcode everything to MP4/MP3, losing quality and time.
5. **Installer/adware and telemetry** distrust.
6. **Resource usage** — Electron/Java front-ends idling at hundreds of MB.
7. **No recovery** — closing the app or losing the network loses the queue.

## 2. Features users actually want

- Paste → see title/thumbnail/qualities within seconds → pick → download. Clear sizes.
- Real resolution list (only what exists), "Best" and "Smallest" shortcuts.
- Audio-only with a choice of MP3/M4A/Opus/FLAC and *honest* labelling of transcodes.
- Subtitles by language, separate or embedded.
- Playlists with per-item selection; batch paste of many links.
- Queue that survives restarts; pause/resume; retry; open file/folder.
- Fast engine updates when a site breaks.
- No ads, no account, no telemetry.

## 3. Recommended architecture (summary)

Rust workspace with three crates:

- `embergrab-core` — pure, synchronous, fully unit-tested logic: URL policy & SSRF rules,
  built-in source registry, media model, yt-dlp JSON parsing, **EmberGrab's own format
  planner** (picks exact streams, decides copy vs. re-encode, estimates size), filename
  sanitising, error classification, units.
- `embergrab-engine` — Tokio runtime: download manager (queue, concurrency, pause/resume,
  retry, recovery), native HTTP downloader (ranges, If-Range validation, rate limiting,
  SSRF-guarded DNS), yt-dlp process backend, FFmpeg conversion pipeline, component manager
  (locate / install / verify yt-dlp, FFmpeg, Deno), SQLite store, settings.
- `embergrab-app` — egui/eframe desktop UI.

The UI never blocks: it sends commands to the engine over a channel and renders snapshots.

## 4. Website support strategy

- **Extraction engine: yt-dlp**, run as a managed, separately-updated executable. It supports
  >1,800 extractors and is updated within days of site changes. Re-implementing YouTube's
  signature/n-parameter JavaScript challenges natively would be a permanent, losing race and is
  close to circumvention territory — not something EmberGrab should own.
- **EmberGrab owns everything around it**: source identification and support levels,
  analysis UI, stream choice (exact format IDs chosen by EmberGrab's planner, not yt-dlp
  defaults), queueing, progress aggregation, recovery, conversion, file naming, history,
  error translation.
- **Native Rust path** for direct media URLs (`.mp4`, `.mp3`, …): no external process,
  resumable with validated range requests.
- Built-in registry of known sources (YouTube, Vimeo, TikTok, …) with an explicit support level
  (Tested / Partial / Experimental). Unknown sites go through yt-dlp's generic extractor and are
  labelled *Experimental*; if yt-dlp reports "Unsupported URL", the user gets a clear message.
- No plugin system. yt-dlp's own plugin loading is disabled (`--no-plugin-dirs`), and user
  yt-dlp config files are ignored (`--ignore-config`).

## 5. Download engine options

| Option | Compatibility | Maintenance | Integration | Verdict |
|---|---|---|---|---|
| Native Rust extractors per site | Low; each site is a moving target | Very high cost | Native | Only for direct media |
| yt-dlp (Python, standalone `.exe`) | Excellent (1,800+ sites, playlists, subs, HLS/DASH) | Very active, near-daily releases | Subprocess + JSON (`-J`, `--progress-template`) | **Selected** for site extraction |
| youtube-dl | Stale | Low activity | Same as yt-dlp | Rejected |
| Rust crates (`rusty_ytdl`, etc.) | YouTube only, frequently broken | Small maintainer base | Native | Rejected |
| aria2 | HTTP/BT only, no extraction | Moderate | Subprocess/RPC | Not needed; native Rust HTTP covers it |

yt-dlp notes:

- Since **2025.11.12** full YouTube support needs an external JS runtime; **Deno** is the
  default and recommended one (others are disabled by default for security). The official
  `yt-dlp.exe` already bundles the `yt-dlp-ejs` scripts. EmberGrab therefore manages Deno as a
  third component and passes it explicitly with `--js-runtimes deno:<path>`.
- Official Windows build is a standalone PyInstaller executable — **no Python install required**,
  which satisfies the "avoid Python" requirement for EmberGrab itself.
- The PyInstaller one-file build spawns a child process; EmberGrab therefore runs every external
  tool inside a **Windows Job Object** (kill-on-close) so cancel/pause kills the whole tree.
- Releases publish `SHA2-256SUMS`; EmberGrab verifies downloads against it.

## 6. Media conversion options

- **FFmpeg** (separate executable) — selected. Stream copy (`-c copy`) whenever the codecs fit
  the target container; re-encoding only when needed and always announced in the UI.
  Progress via `-progress pipe:1`; validation via `ffprobe -of json`.
- Linking libav* into the Rust binary (`ffmpeg-next`) was rejected: complicates builds,
  licensing (static linking + GPL), and crash isolation. A separate process is simpler and
  safer.
- Pure-Rust (symphonia etc.) covers decoding only; no general muxing/encoding.

## 7. Licensing and legal (summary — see LICENCES.md)

- yt-dlp: **Unlicense** (public domain). Redistribution unrestricted.
- Deno: **MIT**.
- FFmpeg: LGPL-2.1+ by default; builds with `--enable-gpl` (x264/x265) are **GPL**. Builds with
  `--enable-nonfree` are not redistributable. EmberGrab invokes FFmpeg as a separate program
  (no linking) and, by default, downloads it from the upstream build provider on the user's
  request rather than redistributing it. If an installer ever bundles FFmpeg, the GPL source
  offer and licence texts must ship with it.
- Codec patents (H.264/HEVC/AAC) may matter in some jurisdictions for *distributed encoders*;
  again an argument for not bundling encoders by default.
- Legal: EmberGrab does not circumvent DRM, paywalls, logins or private-content restrictions.
  DRM-flagged formats are filtered out and reported. Users are responsible for having the
  right to download content.

## 8. Security risks

- Malicious URLs: non-HTTP schemes (`file:`, `javascript:`, UNC paths), credentials in URLs,
  local/private-network targets (SSRF-like attacks against the user's LAN/router), redirects to
  those, DNS rebinding. → strict URL policy, custom DNS resolver that filters private IPs,
  per-hop redirect checks.
- Argument injection into yt-dlp (URL starting with `-`, or crafted options). → no shell, args
  passed as a vector, URL after `--`, `--ignore-config`, `--no-plugin-dirs`.
- Untrusted metadata: titles with path separators, reserved Windows names (`CON`, `NUL`),
  trailing dots, control chars, bidi overrides, extremely long names. → sanitiser + length cap.
- Overwrites: never overwrite; unique names; temp dir per job; move on success.
- Supply chain of managed components: download only from fixed official URLs over HTTPS and
  verify SHA-256 from the same release.
- Opening files: only open files EmberGrab produced, with media extensions.

## 9. Development priorities

1. Core logic + tests (URL policy, planner, parsers).
2. Engine: component manager, analysis, download manager, native HTTP, conversion, store.
3. UI: Home/analysis, Downloads/Queue/Completed, History, Settings.
4. Recovery, duplicates, history search/filter.
5. Per-platform verification and documentation.
6. Profiling, packaging.

## 10. UI framework choice

| Framework | Pros | Cons |
|---|---|---|
| **egui / eframe** | Most widely used Rust GUI; mature Windows support; trivial to bind live progress; small binary with the `glow` backend; idle CPU ≈ 0 when repaints are event-driven | Immediate mode needs repaint discipline; styling is code |
| iced | Elm architecture, polished widgets | Slower iteration, heavier wgpu default |
| Slint | Declarative, low memory with software renderer | Licence terms (GPL / royalty-free with attribution / commercial) need care; less flexible custom drawing |
| Tauri | Web UI flexibility | WebView2 memory footprint, two languages (TS + Rust) |

**Selected: eframe (glow backend).** Repaints are requested only on input, engine events, and at
≤ 4 Hz while downloads are active.

## Sources

- yt-dlp JS runtime requirement: <https://github.com/yt-dlp/yt-dlp/issues/15012>,
  <https://github.com/yt-dlp/ejs>, <https://www.gigazine.net/gsc_news/en/20251113-yt-dlp-required-deno-javascript-runtime>,
  <https://www.osnews.com/story/143423/yt-dlp-will-soon-require-a-full-js-runtime-to-overcome-youtubes-js-challenges/>
- FFmpeg licensing: <https://www.ffmpeg.org/legal.html>, <https://ffmpeg.org/doxygen/8.0/md_LICENSE.html>
- ClipGrab/4K complaints: <https://forum.manjaro.org/t/clipgrab-yt-dlp-no-longer-works-on-youtube/146127>,
  <https://forum.videohelp.com/showthread.php?p=2783599>,
  <https://techcommunity.microsoft.com/discussions/windowsinsiderprogram/clip-grab-not-working---is-there-any-alternative-to-clip-grab/4405632>,
  <https://www.sourceforge.net/software/product/ClipGrab>
- Rust GUI comparison: <https://tritium.legal/blog/desktop>,
  <https://dev.to/trystan_sarrade/how-i-took-my-rust-gui-from-135-mb-to-30-mb-by-ditching-the-gpu-2i7d>,
  <https://knowledge-space.pages.dev/rust/rust-gui/>
