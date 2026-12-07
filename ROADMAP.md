# Roadmap

Where EmberGrab stands and what's left before the first public release. Last updated 2026-12-07 (first testing pass: 10 of 10 tests passed).

## Done

- [x] Core logic: link checks, site list, format planner, error messages, safe file names, settings
- [x] Download engine: queue, pause/resume, retry, speed limit, resume after restart, file checks, conversion
- [x] Installer for yt-dlp, FFmpeg and Deno (official GitHub releases, checksum verified)
- [x] Desktop app in the ClipGrab-style layout: Downloads, History, Settings and About tabs
- [x] Playlists and YouTube Mixes ("Whole playlist" button, item picker, numbered folders)
- [x] Live-verified: direct links, YouTube (video, MP3, playlists, Mixes), Internet Archive
- [x] Docs, CI (build, lint, tests, security audit), MIT/Apache-2.0 licence

## 1. Your testing pass ← we are here

Things only checked in screenshots or by automated tests, never by a person clicking through:

- [x] Downloads table with real downloads: progress, Pause, Cancel, Open target folder
- [x] Right-click menu: open, show in folder, convert, retry, move up/down, copy link
- [x] Playlist item picker (**Choose items…**) and downloading a whole playlist
- [x] Every Format and Quality option, including subtitles
- [x] Convert dialog, and dropping a file on the window
- [x] History tab: search, filters, re-download, clear
- [x] Settings tab: folders, speed limit, parallel downloads, clipboard on/off, component updates
- [x] Closing the app mid-download, then reopening (should resume or show as paused)
- [ ] First run on a clean PC: the setup banner installing yt-dlp, FFmpeg and Deno. The banner shows correctly; the install still needs clicking through

Write down anything that looks wrong, is confusing or breaks. Each problem gets fixed on its own branch.

## 2. Site support

- [ ] YouTube: subtitles, Shorts, channel pages (then raise to **Tested**)
- [ ] Verify the other Experimental sites with openly licensed content: Dailymotion, Rumble, Bilibili, TikTok, Instagram, Facebook, X, Reddit, Pinterest, Tumblr, Twitch, SoundCloud, Bandcamp, Streamable, PeerTube
- [ ] Vimeo: currently needs a login; recheck when yt-dlp updates, otherwise mark it unsupported
- [ ] Remove any site that can't work without an account, instead of listing it

## 3. Release-ready (0.1.0)

- [x] Own EmberGrab icon (flame-tipped download arrow), different from Ember Code's, and embedded in `embergrab.exe` for Explorer, the taskbar and Task Manager
- [x] Version details in the exe (Task Manager shows "EmberGrab", publisher Domin-Studio)
- [ ] Portable ZIP build, and maybe an installer (MSI or Inno Setup) with Start-menu shortcut and uninstaller
- [ ] Option to keep EmberGrab's data and components on another drive (portable mode), useful when C: is full. Started: the `EMBERGRAB_HOME` environment variable works. Still needed: a setting or a `portable` file next to the exe
- [ ] Release workflow in GitHub Actions: build, attach the files and checksums to a GitHub Release
- [ ] Code signing, or a note in the README about the Windows SmartScreen warning
- [ ] "A new EmberGrab version is available" check (components already have one; the app doesn't)
- [ ] Final README screenshot showing real downloads in the table
- [ ] Changelog entry with the date, then tag `v0.1.0` (needs your approval)

## 4. Housekeeping

- [ ] `cargo audit` shows 4 allowed warnings (`chrono` and the `zbus` family are unmaintained, coming in through other libraries). Not security holes, but replace them when upstream does.
- [ ] CONTRIBUTING.md and GitHub issue templates (bug report, site request)
- [ ] Turn on branch protection for `main` so changes go through pull requests with green CI

## Later (after 0.1.0)

- Live streams (record while live)
- Polish translation, and others
- Optional dark theme
- macOS and Linux builds
- Scheduled downloads, and watching a channel or playlist for new videos

## Never

- Bypassing DRM, paywalls, logins or region locks
- Using browser cookies or account credentials
- Telemetry, ads or accounts
