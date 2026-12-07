# Testing

```powershell
cargo test --workspace
```

| Suite | Where | Tests | What it covers |
|---|---|---|---|
| Core unit tests | `crates/embergrab-core/src/**` | 65 | URL policy (SSRF cases, credentials, schemes), link extraction, site identification, yt-dlp argument building (`--` before the URL, the subtitle-language whitelist), yt-dlp JSON and progress parsing against fixtures, the format planner (exact IDs, fallbacks, re-encode detection, DRM and live refusal), error classification, file-name sanitising (reserved Windows names, length, traversal), settings normalisation |
| Engine unit tests | `crates/embergrab-engine/src/**` | 37 | Job state model, SQLite store (jobs, history, filters, corrupt rows), settings file (atomic save, corrupt-file recovery), component discovery and checksum parsing, FFprobe parsing and FFmpeg argument building, progress aggregation, rate limiter, guarded DNS resolver |
| Native downloader | `crates/embergrab-engine/tests/native_download.rs` | 7 | Against a local HTTP server with fault injection: complete download, reconnect after a dropped connection (206 + `If-Range`), pause and resume from the offset, a changed remote file restarts instead of corrupting, a server without ranges restarts cleanly, HTML detection, and the strict policy refusing local targets |
| Conversion | `crates/embergrab-engine/tests/conversion.rs` | 5 | Real FFmpeg on synthetic clips: MKV→MP4 stream copy (lossless), VP9→MOV re-encode, audio extraction to MP3/M4A/Opus/FLAC/WAV (with cover art where supported), subtitle embedding with ISO 639-2 tags, cancellation. **Skipped when FFmpeg isn't installed.** |
| End to end | `crates/embergrab-engine/tests/engine_e2e.rs` | 2 | Through the public `Engine` API: analyse and download a direct link into the final folder with a history entry, and an interrupted job recovered as paused after a restart |

Fixtures live in `crates/embergrab-core/tests/fixtures/` (yt-dlp JSON written from yt-dlp's documented output format). The tests never contact real websites and never download real media.

## Live tests (opt-in)

`crates/embergrab-engine/tests/live_sites.rs` checks real websites through the public `Engine` API. It's ignored by default and never runs in CI:

```powershell
cargo test -p embergrab-engine --test live_sites -- --ignored --nocapture
```

- `live_sites` installs yt-dlp and Deno with EmberGrab's own installer, then downloads a YouTube video (smallest quality, MKV), YouTube audio (MP3) and an Internet Archive video. All of these are Blender open movies (CC BY).
- `live_all_sites` downloads the smallest version of a public example for every built-in site (the links yt-dlp's own tests use), validates it and deletes it, then prints a results table.
- `live_playlists` checks a video link inside a playlist: the playlist is offered, a private playlist gets a clear message, and a Mix becomes the public Mix whose first two items download into a numbered playlist folder.

Everything goes to `test-output/live/` (git-ignored), or to `$EMBERGRAB_LIVE_DIR`. Record the results in the verification log in [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md).

## Manual testing

These still need to be checked by hand, and they're why most sites are still *Experimental* (see [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md)):

- Live analysis and download for the remaining built-in sites, with openly licensed content.
- UI flows: clipboard pick-up, playlist item selection, pause/resume/cancel from the table, convert dialog, history filters.

When you verify a site, note the date, the yt-dlp version and what you tested in [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md).
