<p align="center">
  <img src="assets/brand/embergrab-icon.svg" width="96" alt="EmberGrab logo: a flame-tipped download arrow">
</p>

<h1 align="center">EmberGrab</h1>

<p align="center">
  A simple, fast desktop downloader for videos and audio, written in Rust.<br>
  Paste a link, choose format and quality, download. No surprise re-encodes.
</p>

<p align="center">
  <a href="https://github.com/Domin-Studio/EmberGrab/actions/workflows/ci.yml"><img src="https://github.com/Domin-Studio/EmberGrab/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/licence-MIT%20or%20Apache--2.0-blue" alt="MIT or Apache-2.0">
</p>

<p align="center">
  <img src="docs/images/embergrab-downloads.png" width="780" alt="EmberGrab downloading four Blender open movies at once: Site, Title, Quality, Format and Progress columns, three running in parallel at 40 MB/s and one waiting">
</p>

## Get EmberGrab

Two downloads are on the [Releases page](https://github.com/Domin-Studio/EmberGrab/releases):

- **Installer** (`EmberGrab-…-setup-x64.exe`): installs for your user, no admin rights needed, with a Start-menu shortcut and an uninstaller.
- **Portable ZIP** (`EmberGrab-…-portable-x64.zip`): unzip anywhere, even a USB stick or a second drive. Settings, history and components stay in that folder.

> **The first release (0.1.0) is being prepared.** Until it's published, [build EmberGrab from source](#building) — it takes one command.

EmberGrab isn't code-signed yet, so Windows SmartScreen may show *"Windows protected your PC"*. Click **More info → Run anyway**. You can compare the file with `SHA256SUMS.txt` on the release page.

On first start, EmberGrab offers to install the free tools it uses for websites (yt-dlp, FFmpeg and Deno, about 200 MB) with one click.

## What it does

- **Paste a link → pick Format and Quality → download.** Copy a link anywhere and EmberGrab picks it up when you switch to it.
- **Video or audio.** MP4, MKV, WebM, MOV, AVI, or MP3, M4A, AAC, Opus, FLAC, WAV and the original audio stream.
- **Knows what you'll get before it starts.** It plans the exact streams, shows the file type and size, and labels every choice *No quality loss* or *Will re-encode*. It copies streams whenever it can and only converts when the format you picked needs it.
- **Subtitles**, uploaded or auto-generated, as SRT/VTT/ASS files or embedded in the video.
- **Playlists, channels and Mixes.** Paste a playlist, a channel or a video from a playlist, click *Whole playlist*, and pick exactly the items you want. Each playlist gets its own numbered folder.
- **A real download manager.** Queue, parallel downloads, pause, resume, cancel, automatic retry, reorder and a speed limit.
- **Reliable recovery.** Interrupted downloads continue where they stopped, even after closing the app, and every finished file is checked before it's moved into place.
- **Convert files you already have.** Right-click a finished download, or drop a media file on the window.
- **History** with search and filters, plus a warning before you download something twice.
- **Private.** No telemetry, no accounts, no ads. Everything stays on your computer.

<p align="center">
  <img src="docs/images/embergrab-playlist.png" width="49%" alt="Choosing 3 of 138 videos from the Blender Studio YouTube channel">
  <img src="docs/images/embergrab-context-menu.png" width="49%" alt="Finished downloads with the right-click menu: Open, Show in folder, Convert, Copy link, Remove from list">
</p>

## Supported sites (honestly)

Every site below was checked with a real download in December 2026. The app shows the support level next to every link.

| Level | Sites |
|---|---|
| **Tested**: everything verified | YouTube (videos, Shorts, channels, playlists, Mixes, subtitles), direct media links |
| **Partial**: real download verified | Dailymotion, Rumble, TikTok, Instagram, Facebook, X (Twitter), Pinterest, Twitch, SoundCloud, Bandcamp, Streamable, PeerTube, Internet Archive |
| **Experimental**: may not work | Bilibili and Tumblr (both currently refuse downloads), streaming manifests, and any other site (tried with a generic extractor) |

Vimeo and Reddit now require an account, so they're no longer listed. Details, limits and the full verification log are in [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md).

EmberGrab does **not** bypass DRM, paywalls, logins or any other access control. Only download media you have the right to download.

## How it works

EmberGrab is a native Rust app (egui). Its own engine handles what makes downloading pleasant: format planning, the queue, resume and recovery, file validation, duplicate detection, safe file names and history. Direct links are downloaded by its built-in HTTP downloader.

For websites it runs three well-known open-source tools as separate programs, installed on first use from their official GitHub releases (SHA-256 verified):

| Component | Used for | Licence |
|---|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Reading video pages and fetching streams | Unlicense |
| [FFmpeg](https://ffmpeg.org) ([BtbN builds](https://github.com/BtbN/FFmpeg-Builds)) | Merging, conversion and file checks | GPL-3.0 |
| [Deno](https://github.com/denoland/deno) | JavaScript runtime yt-dlp needs for full YouTube support | MIT |

No Python install is needed, and there are no plugins: all site support is built in. Settings → About has a **Check for updates** button; it only links to the new release and never installs anything by itself. More in [ARCHITECTURE.md](ARCHITECTURE.md).

## Building

```powershell
git clone https://github.com/Domin-Studio/EmberGrab.git
cd EmberGrab
cargo run --release -p embergrab
```

Requires Rust 1.95 or newer and the Microsoft C++ Build Tools. Full instructions, including portable mode: [BUILDING.md](BUILDING.md).

## Documentation

| | |
|---|---|
| [BUILDING.md](BUILDING.md) | Build and run from source, portable mode |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Reporting bugs, requesting sites, sending changes |
| [DEVELOPMENT.md](DEVELOPMENT.md) | Project layout and conventions |
| [ARCHITECTURE.md](ARCHITECTURE.md) | How the app, engine and external tools fit together |
| [TESTING.md](TESTING.md) | Test suites, including the opt-in live site tests |
| [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md) | Sites, support levels, verification log |
| [ROADMAP.md](ROADMAP.md) | What's done and what's next |
| [SECURITY.md](SECURITY.md) | Security model and how to report a vulnerability |
| [LICENCES.md](LICENCES.md) | Licences of EmberGrab and everything it uses |
| [CHANGELOG.md](CHANGELOG.md) | Release notes |

## Licence

EmberGrab is dual-licensed under the [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) licence, at your option. The external components keep their own licences; see [LICENCES.md](LICENCES.md). The films in the screenshots are Blender Foundation open movies (CC BY).

Made by Domin-Studio.
