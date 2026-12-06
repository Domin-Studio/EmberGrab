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

## Manual testing

These still need to be checked by hand, and they're why every site is *Experimental* (see [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md)):

- Live analysis and download through yt-dlp for each built-in site, with openly licensed content.
- The first-run component installer against the live GitHub releases.
- UI flows: clipboard pick-up, playlist item selection, pause/resume/cancel from the table, convert dialog, history filters.

When you verify a site, note the date, the yt-dlp version and what you tested in [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md).
