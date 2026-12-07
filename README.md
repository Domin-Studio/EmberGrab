<p align="center">
  <img src="assets/brand/embergrab-icon.svg" width="88" alt="EmberGrab logo: a flame-tipped download arrow">
</p>

<h1 align="center">EmberGrab</h1>

<p align="center">
  A simple, fast desktop downloader for videos and audio, written in Rust.<br>
  Paste a link, choose format and quality, download. No surprise re-encodes.
</p>

<p align="center">
  <img src="docs/images/embergrab-downloads.png" width="760" alt="EmberGrab's Downloads tab: link field, Format and Quality dropdowns, Download button and the current downloads table">
</p>

> **Status: early development (0.1.0, unreleased).** There are no installers yet — build it from source (see [BUILDING.md](BUILDING.md)). Windows 10/11 is the target platform.

## What it does

- **Paste a link → pick Format and Quality → download.** Copy a link anywhere and EmberGrab picks it up when you switch to it.
- **Video or audio.** MP4, MKV, WebM, MOV, AVI — or MP3, M4A, AAC, Opus, FLAC, WAV, or the original audio stream.
- **Knows what you'll get before it starts.** EmberGrab plans the exact streams, shows the file type and size, and labels every choice as *No quality loss* or *Will re-encode*. It copies streams whenever it can and only converts when the format you picked requires it.
- **Subtitles.** Uploaded or auto-generated, as SRT/VTT/ASS files, embedded into the video, or both.
- **Playlists and batches.** Paste a video that's part of a playlist or YouTube Mix and click *Whole playlist*, then pick the items you want. Each playlist gets its own numbered folder. You can also paste several links at once.
- **A real download manager.** Queue, pause, resume, cancel, retry (automatic with back-off), reorder, speed limit and parallel downloads.
- **Reliable recovery.** Interrupted downloads resume from where they stopped (HTTP range resume with validation), survive app restarts, and every finished file is checked with FFprobe before it is moved into place.
- **Convert files you already have** — right-click a finished download, or drop a media file on the window.
- **History** with search and filters, and tidy output folders (Videos, Audio, one folder per playlist).
- **Private.** No telemetry, no accounts, no ads. History and settings stay on your computer.

## Supported sites — honestly

EmberGrab has built-in support for direct media links and for YouTube, Vimeo, Dailymotion, Rumble, Bilibili, TikTok, Instagram, Facebook, X, Reddit, Pinterest, Tumblr, Twitch, SoundCloud, Bandcamp, Internet Archive, Streamable and PeerTube (Framatube). Other sites are tried with a generic extractor.

**Verified so far:** direct media links (_Tested_), plus **YouTube** (videos, audio, playlists and Mixes) and the **Internet Archive** (_Partial_), last checked on 2026-12-06. All other sites are _Experimental_: recognised and handled, but not yet verified by EmberGrab. Vimeo currently needs an account, so it doesn't work. The app shows the level next to every link, and [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md) has the details and the verification log.

EmberGrab does **not** bypass DRM, paywalls, logins or any other access control. Only download media you have the right to download.

## How it works

EmberGrab is a native Rust app (egui). Its own engine handles the parts that make downloading pleasant: format planning, the queue, resume and recovery, file validation, duplicate detection, safe file naming and history. Direct links are downloaded by EmberGrab's built-in HTTP downloader.

For websites it uses two well-known open-source tools as separate programs, which it installs on first use from their official GitHub releases (SHA-256 verified):

| Component | Used for | Licence |
|---|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Reading video pages and fetching streams | Unlicense |
| [FFmpeg](https://ffmpeg.org) ([BtbN builds](https://github.com/BtbN/FFmpeg-Builds)) | Merging, conversion and file checks | GPL-3.0 |
| [Deno](https://github.com/denoland/deno) | JavaScript runtime yt-dlp needs for full YouTube support | MIT |

No Python install is needed, and there are no plugins or extensions: all site support is built in. More in [ARCHITECTURE.md](ARCHITECTURE.md).

## Building

```powershell
git clone https://github.com/Domin-Studio/EmberGrab.git
cd EmberGrab
cargo run --release -p embergrab
```

Requires the Rust toolchain (1.95 or newer). Full instructions: [BUILDING.md](BUILDING.md).

## Documentation

| | |
|---|---|
| [BUILDING.md](BUILDING.md) | Build and run from source |
| [DEVELOPMENT.md](DEVELOPMENT.md) | Project layout, conventions, how to contribute |
| [ARCHITECTURE.md](ARCHITECTURE.md) | How the app, engine and external tools fit together |
| [TESTING.md](TESTING.md) | Test suites and what they cover |
| [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md) | Sites, support levels and limitations |
| [SECURITY.md](SECURITY.md) | Security model and how to report a vulnerability |
| [LICENCES.md](LICENCES.md) | Licences of EmberGrab and everything it uses |
| [CHANGELOG.md](CHANGELOG.md) | Release notes |

## Licence

EmberGrab is dual-licensed under the [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) licence, at your option. The external components keep their own licences — see [LICENCES.md](LICENCES.md).

Made by Domin-Studio.
