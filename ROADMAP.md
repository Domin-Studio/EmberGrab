# Roadmap

Where EmberGrab stands and what's left before the first public release. Last updated 2026-12-07. Sections 1–4 are done, apart from the two steps that need the owner's approval (marked 🔒).

## Done

- [x] Core logic: link checks, site list, format planner, error messages, safe file names, settings
- [x] Download engine: queue, pause/resume, retry, speed limit, resume after restart, file checks, conversion
- [x] Installer for yt-dlp, FFmpeg and Deno (official GitHub releases, checksum verified)
- [x] Desktop app in the ClipGrab-style layout: Downloads, History, Settings and About tabs
- [x] Playlists and YouTube Mixes ("Whole playlist" button, item picker, numbered folders)
- [x] Docs, CI (build, lint, tests, security audit), MIT/Apache-2.0 licence

## 1. Manual testing pass ✓

Things only checked in screenshots or by automated tests, never by a person clicking through:

- [x] Downloads table with real downloads: progress, Pause, Cancel, Open target folder
- [x] Right-click menu: open, show in folder, convert, retry, move up/down, copy link
- [x] Playlist item picker (**Choose items…**) and downloading a whole playlist
- [x] Every Format and Quality option, including subtitles
- [x] Convert dialog, and dropping a file on the window
- [x] History tab: search, filters, re-download, clear
- [x] Settings tab: folders, speed limit, parallel downloads, clipboard on/off, component updates
- [x] Closing the app mid-download, then reopening (should resume or show as paused)
- [x] First run on a clean PC: the setup banner installs yt-dlp, FFmpeg and Deno, then the link is retried automatically

## 2. Site support ✓

- [x] YouTube: subtitles, Shorts, channel pages verified, raised to **Tested**
- [x] Every other site checked with a real download (`live_all_sites`). 13 pass and are **Partial**; Bilibili (HTTP 567) and Tumblr (HTTP 403) currently refuse downloads and stay Experimental with a note
- [x] Vimeo: still needs a login with the latest yt-dlp, so it was removed
- [x] Sites that need an account removed: Vimeo and Reddit

## 3. Release-ready (0.1.0) ✓

- [x] Own EmberGrab icon (flame-tipped download arrow), different from Ember Code's, and embedded in `embergrab.exe` for Explorer, the taskbar and Task Manager
- [x] Version details in the exe (Task Manager shows "EmberGrab", publisher Domin-Studio)
- [x] Portable ZIP, and a per-user Inno Setup installer with Start-menu shortcut and uninstaller
- [x] Portable mode: a `portable.txt` next to the exe (included in the ZIP) or `EMBERGRAB_HOME` keeps everything in one folder, e.g. on D:
- [x] Release workflow: a `v*` tag builds the ZIP, the installer and `SHA256SUMS.txt` and creates a **draft** GitHub Release
- [x] README and release notes explain the SmartScreen warning (code signing needs a paid certificate; see Later)
- [x] "Check for updates" in About, plus an optional check on startup (links to the release, never installs)
- [x] README with new screenshots: parallel downloads, playlist picker, right-click menu
- [ ] 🔒 Date the changelog, tag `v0.1.0`, review the draft release and publish it (needs your approval)

## 4. Housekeeping ✓

- [x] `chrono` (unmaintained) replaced. The 3 remaining audit warnings (`zbus` family) only come from the UI library's Linux accessibility backend and aren't part of the Windows app
- [x] CONTRIBUTING.md, bug-report and site-request issue forms, pull request template
- [ ] 🔒 Turn on branch protection for `main` so changes go through pull requests with green CI (a repository setting; needs your approval)

## Later (after 0.1.0)

- Code signing (removes the SmartScreen warning)
- Recheck Bilibili and Tumblr after yt-dlp updates
- Live streams (record while live)
- Polish translation, and others
- Optional dark theme
- macOS and Linux builds
- Scheduled downloads, and watching a channel or playlist for new videos

## Never

- Bypassing DRM, paywalls, logins or region locks
- Using browser cookies or account credentials
- Telemetry, ads or accounts
