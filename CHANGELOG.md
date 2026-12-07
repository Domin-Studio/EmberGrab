# Changelog

All notable changes to EmberGrab are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased] — 0.1.0

First development version. Not released yet.

### Added
- Desktop app with a classic one-screen grabber layout: status banner, link field with clipboard pick-up, Format and Quality dropdowns, a download button, a current-downloads table and actions for the selected download. Tabs for Downloads, History, Settings and About.
- Format planner that picks exact streams and shows the file type, estimated size and whether the result is lossless or needs a re-encode, before downloading.
- Video (MP4, MKV, WebM, MOV, AVI), video-without-sound and audio (MP3, M4A, AAC, Opus, FLAC, WAV, original) output.
- Subtitles (uploaded or auto-generated) as SRT/VTT/ASS files or embedded into the video.
- Playlists with item selection, and batch analysis of several links at once. A video opened from a playlist or YouTube Mix offers the whole list. The personal "My Mix" becomes the public Mix for that video, Mixes are capped at 50 items, and private playlists get a clear message.
- Download manager: queue, pause/resume, cancel, retry with back-off, reorder, parallel downloads and a global speed limit.
- Native HTTP downloader with range resume, validation of the remote file (`If-Range`), reconnects and size checks.
- Recovery of interrupted downloads after a restart; FFprobe validation of every finished file.
- Conversion of existing files (stream copy where possible).
- History with search, a source filter and date filters, plus duplicate warnings.
- Built-in support for direct links and 16 sites, plus a generic extractor. YouTube is Tested; Dailymotion, Rumble, TikTok, Instagram, Facebook, X, Pinterest, Twitch, SoundCloud, Bandcamp, Streamable, PeerTube and the Internet Archive are Partial (verified with real downloads).
- Component installer for yt-dlp, FFmpeg and Deno from official GitHub releases with SHA-256 verification.
- SSRF protection, safe process launching and safe file naming (see SECURITY.md).
- Own EmberGrab icon (flame-tipped download arrow) embedded in the exe with version details, so Task Manager shows "EmberGrab".
- Portable mode: a `portable.txt` file next to the exe, or `EMBERGRAB_HOME`, keeps settings, data and components in one folder.
- "Check for updates" in About and an optional check on startup. It only links to the new release.
- Windows installer (per user, no admin rights) and portable ZIP, built by the release workflow with SHA-256 checksums.
- After the first-run setup, a link that failed because a component was missing is retried automatically.
- Opt-in live test suite that downloads from every built-in site.

### Removed
- Vimeo and Reddit as built-in sites: both now require an account, which EmberGrab never uses.

### Security
- Updated `zip` to 9.9, `rusqlite` to 0.43 (bundled SQLite) and `serde_json` to 1.0.157 to fix RUSTSEC advisories.
- Replaced the unmaintained `chrono` crate.
