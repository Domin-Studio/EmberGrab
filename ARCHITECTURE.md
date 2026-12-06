# Architecture

```
┌────────────────────────── embergrab (app, UI thread) ──────────────────────────┐
│  eframe/egui: Downloads · History · Settings · About                           │
│  sends Command ───────────────────────────┐        ┌──── drains Event per frame│
└───────────────────────────────────────────┼────────┼───────────────────────────┘
                                            ▼        │
┌──────────────────── embergrab-engine (own thread + Tokio runtime) ─────────────┐
│ Manager (actor)                                                                 │
│  ├─ analysis ──► native probe (direct links) | yt-dlp -J (sites)               │
│  ├─ queue ─────► workers (≤ max_concurrent)                                    │
│  │                ├─ native downloader (Range/If-Range resume, rate limiter)   │
│  │                ├─ yt-dlp download (progress template, Job Object)           │
│  │                ├─ FFmpeg convert (only if needed) + FFprobe validation      │
│  │                └─ move into place (unique name, never overwrite)            │
│  ├─ store ─────► SQLite (jobs for recovery, history)                           │
│  ├─ components ► installer (GitHub releases, SHA-256, atomic swap)             │
│  └─ thumbnails ► fetch + decode + disk cache                                   │
└─────────────────────────────────────────────────────────────────────────────────┘
                     uses ▼ pure logic
┌──────────────────────────── embergrab-core ─────────────────────────────────────┐
│ url_policy · sources · ytdlp (args/parsing) · planner · errors · filename ·     │
│ settings · units                                                                │
└─────────────────────────────────────────────────────────────────────────────────┘
```

## Threads and messaging

- The **UI thread** only renders. It holds an `Engine` handle, sends `Command`s (`Analyse`, `Enqueue`, `Pause`, `Convert`, `InstallComponent`, …) and drains `Event`s (`Analysed`, `JobUpdated`, `Components`, `Notice`, …) at the start of every frame. The engine calls a *wake* callback, which asks egui to repaint whenever an event arrives, so the UI is idle when nothing happens.
- The **engine** runs a multi-threaded Tokio runtime on its own OS thread. The `Manager` is an actor: it owns all job state and processes commands and worker results one at a time, so no locks are needed around the queue.

## Analyse → plan → download

1. **Validate** the link (`url_policy`): http(s) only, no embedded credentials, and no private, loopback or link-local targets unless the user allowed local network access.
2. **Identify** it (`sources`): a built-in site, a direct media file, a manifest, or generic.
3. **Analyse.** Direct files are probed with HEAD/GET by the native client. Sites go through `yt-dlp -J`, whose JSON is parsed into `MediaInfo` or `PlaylistInfo`.
4. **Plan** (`planner`). The user's Format and Quality choice becomes exact stream IDs (with a fallback selector), merge settings, a conversion step if needed, a size estimate and a `QualityImpact` (`Lossless` / `Reencode` / `LosslessFromLossy`). The UI shows this before anything downloads.
5. **Download** in a hidden per-job temp folder next to the destination (`.embergrab-tmp`), then **probe and validate** the result. Convert only if the plan or the probe says so, preferring stream copy. Finally **move** the file to a unique, sanitised name; existing files are never overwritten.

## Recovery

Jobs are stored in SQLite with their full spec and status. On start, jobs that were running are restored as *Paused* (or resumed if the user enabled that), and partial native downloads continue with `Range` + `If-Range`. If the server's file changed, or the server ignores ranges, the download restarts cleanly instead of producing a corrupt file. Transient failures are retried automatically after 10 s, 30 s and 90 s.

## External tools

yt-dlp, FFmpeg/FFprobe and Deno run as **separate processes**, never linked in. Every process runs in a Windows Job Object with kill-on-close, so nothing is left running if EmberGrab exits or crashes, and with `CREATE_NO_WINDOW`. The installer downloads only from fixed `github.com` release URLs (redirects are limited to GitHub's hosts), checks SHA-256 against the published checksums, extracts only the needed files and swaps them into place atomically.

## Storage

- `settings.json`: written atomically. A corrupt file is set aside as `.json.invalid` and defaults are used.
- `embergrab.sqlite3` (SQLite, WAL): the `jobs` table holds the queue and recovery state, and `history` holds finished downloads for search and duplicate detection.
- Thumbnail cache: small decoded JPEG/PNG/WebP files, pruned after 30 days.
