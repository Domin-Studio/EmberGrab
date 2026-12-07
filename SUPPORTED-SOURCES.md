# Supported sources

EmberGrab only lists what it has checked. The app shows the level next to every analysed link.

| Level | Meaning |
|---|---|
| **Tested** | Verified end to end with real downloads, including the site's extra features (playlists, subtitles, audio). |
| **Partial** | A real download was verified end to end. Some URL types or features are not yet checked. |
| **Experimental** | Recognised and handled by the extraction engine (yt-dlp), but either not verified or currently failing. It may work, or the site may have changed. |

## Current status (0.1.0, checked 2026-12-07)

| Source | Level | Notes |
|---|---|---|
| Direct media links (`.mp4`, `.mkv`, `.webm`, `.mp3`, `.m4a`, `.flac`, …) | **Tested** | Downloaded by EmberGrab's own HTTP downloader with resume. Covered by the automated test suite (complete download, reconnect, pause/resume, changed-file restart). |
| YouTube | **Tested** | Videos, Shorts, channel pages, playlists and Mixes (capped at 50 items), audio, subtitles. Private playlists and your personal "My Mix" need your account, so they're not supported; for "My Mix", EmberGrab offers the public Mix for that video instead. Members-only and age-restricted videos aren't supported. Needs Deno, which EmberGrab installs. |
| Dailymotion | **Partial** | Single video verified. |
| Rumble | **Partial** | Single video verified. |
| TikTok | **Partial** | Single public video verified. Private and region-restricted posts aren't supported. |
| Instagram | **Partial** | Public reel verified. Posts that need login aren't supported. |
| Facebook | **Partial** | Public video verified. |
| X (Twitter) | **Partial** | Public post with video verified. Protected accounts aren't supported. |
| Pinterest | **Partial** | Video pin verified. |
| Twitch | **Partial** | Public clip verified. Live streams and subscriber-only VODs aren't supported. |
| SoundCloud | **Partial** | Track verified (original audio, no re-encode). Go+ (paid) tracks aren't supported. |
| Bandcamp | **Partial** | Track verified. Playlists (albums) not yet checked. |
| Streamable | **Partial** | Single video verified. |
| PeerTube (framatube.org) | **Partial** | Single video verified. Other PeerTube instances are handled as Generic. |
| Internet Archive | **Partial** | Single video verified. |
| Bilibili | Experimental | **Currently failing:** analysis works, but Bilibili's servers refused downloads from outside China (HTTP 567). |
| Tumblr | Experimental | **Currently failing:** Tumblr refused the requests (HTTP 403). |
| HLS/DASH manifests (`.m3u8`, `.mpd`) | Experimental | Unencrypted streams only. |
| Any other site | Experimental (Generic) | Tried with yt-dlp's generic extractor; works for many pages with embedded video. |

### Removed

These sites now require a logged-in account for most or all videos. EmberGrab never uses accounts or browser cookies, so they're no longer listed as supported. Their links are still tried as Generic, and you get a clear "login required" message if that fails.

| Site | Why |
|---|---|
| Vimeo | "The web client only works when logged-in" (December 2026). |
| Reddit | "Account authentication is required" (December 2026). |

## Verification log

| Date | yt-dlp | What was checked | Result |
|---|---|---|---|
| 2026-12-06 | 2026.12.06 (+ Deno 2.9.8) | YouTube: Blender *Big Buck Bunny*, smallest video into MKV (AV1 + AAC, stream copy), and audio to MP3 128 kbps | ✓ |
| 2026-12-06 | 2026.12.06 | YouTube Mix from a `watch?v=…&list=RDMM…` link → public Mix (50 items) → first 2 items into `Playlists/<Mix title>/01 - …` | ✓ |
| 2026-12-06 | 2026.12.06 | YouTube private playlist → clear "private" message | ✓ |
| 2026-12-06 | 2026.12.06 | Internet Archive: *BigBuckBunny_124* → MKV | ✓ |
| 2026-12-06 | — | Component installer: yt-dlp and Deno from the live GitHub releases, SHA-256 checked | ✓ |
| 2026-12-07 | 2026.12.06 | Manual pass in the app: video, MP3, subtitles, playlist picker, pause/resume, right-click menu, convert, drag and drop, history, settings, restart recovery, first-run setup | ✓ |
| 2026-12-07 | 2026.12.06 | All built-in sites with yt-dlp's own public test links (`live_all_sites`): smallest quality downloaded, validated with FFprobe, then deleted. Passed: Dailymotion, Rumble, TikTok, Instagram, Facebook, X, Pinterest, Twitch, SoundCloud, Bandcamp, Streamable, PeerTube, YouTube Shorts | ✓ |
| 2026-12-07 | 2026.12.06 | YouTube channel page (`@BlenderStudio/videos`) → playlist of the channel's videos | ✓ |
| 2026-12-07 | 2026.12.06 | Bilibili (HTTP 567), Tumblr (HTTP 403) | ✗ (site refused) |
| 2026-12-07 | 2026.12.06 | Vimeo and Reddit → "login required" | ✗ (removed) |

Repeat these checks with `cargo test -p embergrab-engine --test live_sites -- --ignored --nocapture` (see [TESTING.md](TESTING.md)).

## What EmberGrab will never do

- Bypass DRM, encryption, paywalls, logins, age gates, geo-blocking or any other access control. DRM-only media is detected and refused with a clear message.
- Use your browser cookies or account credentials.
- Download live streams (not supported yet).

## Verifying a source

See [TESTING.md](TESTING.md#live-tests-opt-in). Use public, preferably openly licensed content, and record the date, the yt-dlp version and what was checked here when a level changes.
