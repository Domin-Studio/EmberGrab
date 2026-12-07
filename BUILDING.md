# Building EmberGrab

EmberGrab targets **Windows 10 and 11 (x64)**. The core and engine crates are portable Rust, but the app, the process handling (Job Objects) and the component installer are only tested on Windows.

## Requirements

- **Rust** 1.95 or newer — install from <https://rustup.rs>. The repository's `rust-toolchain.toml` selects the stable channel with `rustfmt` and `clippy`.
- **Microsoft C++ Build Tools** (the "Desktop development with C++" workload), which Rust's MSVC toolchain needs for linking. The SQLite and TLS dependencies are compiled from source, so a C compiler must be available.
- About 6 GB of free disk space for a debug build plus a release build.

You do **not** need Python, yt-dlp, FFmpeg or Deno to build. The app installs those itself on first use, and the tests that need FFmpeg skip themselves when it isn't available.

## Build and run

```powershell
git clone https://github.com/Domin-Studio/EmberGrab.git
cd EmberGrab

# Debug build (fast to compile, shows a console window with logs)
cargo run -p embergrab

# Release build (optimised, no console window)
cargo build --release -p embergrab
.\target\release\embergrab.exe
```

You can pass links on the command line, and EmberGrab analyses them on start:

```powershell
.\target\release\embergrab.exe "https://example.com/video.mp4"
```

### Keeping build output off a full drive

Cargo writes everything to `target\` inside the repository. To put it somewhere else, for example on a bigger drive:

```powershell
$env:CARGO_TARGET_DIR = "D:\cargo-target\embergrab"
cargo build --release -p embergrab
```

## Where EmberGrab keeps its files

| What | Where |
|---|---|
| Settings (`settings.json`) | `%APPDATA%\Domin-Studio\EmberGrab\config\` |
| Queue and history (SQLite) | `%LOCALAPPDATA%\Domin-Studio\EmberGrab\data\` |
| Installed components (yt-dlp, FFmpeg, Deno) | `%LOCALAPPDATA%\Domin-Studio\EmberGrab\data\tools\` |
| Logs (rotated daily, 7 kept) | `%LOCALAPPDATA%\Domin-Studio\EmberGrab\data\logs\` |
| Downloads (default) | `Downloads\EmberGrab\Videos`, `\Audio`, `\Playlists` |

Settings → About has buttons that open the logs and data folders. Set `EMBERGRAB_LOG=debug` before starting the app for more detailed logs.

## Portable mode

Put an empty file named `portable.txt` (or `portable`) next to `embergrab.exe`, and EmberGrab keeps its settings, data, components and downloads in that folder instead of in AppData. The portable ZIP on the Releases page already contains it. Alternatively, set `EMBERGRAB_HOME` to any folder:

```powershell
$env:EMBERGRAB_HOME = "D:\EmberGrab-portable"
.\target\release\embergrab.exe
```

## Using system-wide tools

If `yt-dlp`, `ffmpeg`/`ffprobe` or `deno` are already on your `PATH`, EmberGrab finds and uses them, and Settings shows them as *system*. Components installed by EmberGrab take priority over those on `PATH`.

## Packaging

The [release workflow](.github/workflows/release.yml) builds the portable ZIP and the installer ([`packaging/windows/embergrab.iss`](packaging/windows/embergrab.iss), Inno Setup 6) on every `v*` tag and creates a **draft** GitHub Release with `SHA256SUMS.txt`. To build the installer locally, install Inno Setup 6 and run:

```powershell
cargo build --release -p embergrab
$ico = Get-ChildItem target\release\build -Recurse -Filter embergrab.ico | Select-Object -First 1
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" "/DIconFile=$($ico.FullName)" packaging\windows\embergrab.iss
```
