# Supported sources

EmberGrab only calls a site **Tested** after it has been verified end to end: analysis, quality choice, video download, audio download and the resulting file. Until then, a site is listed honestly as **Experimental**. The app shows the level next to every analysed link.

| Level | Meaning |
|---|---|
| **Tested** | Verified end to end with real downloads. |
| **Partial** | Common cases verified; some URL types or features are not. |
| **Experimental** | Recognised and handled by the extraction engine (yt-dlp), but not yet verified by EmberGrab. It may work, or the site may have changed. |

## Current status (0.1.0, checked 2026-12-06)

| Source | Level | Playlists | Subtitles | Notes |
|---|---|---|---|---|
| Direct media links (`.mp4`, `.mkv`, `.webm`, `.mp3`, `.m4a`, `.flac`, …) | **Tested** | — | — | Downloaded by EmberGrab's own HTTP downloader with resume. Verified by the automated test suite against a local server (complete download, reconnect, pause/resume, changed-file restart). |
| HLS/DASH manifests (`.m3u8`, `.mpd`) | Experimental | — | — | Unencrypted streams only. |
| YouTube | **Partial** | ✓ | ✓ | Public videos, Shorts, public and unlisted playlists, and Mixes (capped at 50 items). **Verified:** single video, audio to MP3, playlist and Mix items into a numbered playlist folder. Not yet verified: subtitles, Shorts, channels. Private playlists and your personal "My Mix" need your account, so they're not supported (for "My Mix", EmberGrab offers the public Mix for that video instead). Members-only and age-restricted videos aren't supported either. Needs Deno. |
| Vimeo | Experimental | ✓ | ✓ | **Currently not working:** Vimeo's web client now requires a logged-in account for most videos (December 2026), and EmberGrab doesn't use accounts. Password-protected and paid videos aren't supported either. |
| Dailymotion | Experimental | ✓ | ✓ | Public videos and playlists. |
| Rumble | Experimental | — | — | Public videos. |
| Bilibili | Experimental | ✓ | ✓ | Public videos. Some high qualities need a logged-in account (not supported). |
| TikTok | Experimental | — | ✓ | Public videos. Private and region-restricted posts are not supported. |
| Instagram | Experimental | — | — | Public posts and reels. Many posts require login, which EmberGrab does not support. |
| Facebook | Experimental | — | ✓ | Public videos and reels only. |
| X (Twitter) | Experimental | — | — | Public posts with video. Protected accounts are not supported. |
| Reddit | Experimental | — | — | Public posts with hosted video (v.redd.it). |
| Pinterest | Experimental | — | — | Public video pins. |
| Tumblr | Experimental | — | — | Public posts with video. |
| Twitch | Experimental | — | — | Public clips and past broadcasts. Live streams and subscriber-only VODs are not supported. |
| SoundCloud | Experimental | ✓ | — | Tracks available for streaming. Go+ (paid) tracks are not supported. |
| Bandcamp | Experimental | ✓ | — | Tracks and albums the artist streams publicly. |
| Internet Archive | **Partial** | ✓ | — | Public items. **Verified:** single video download. |
| Streamable | Experimental | — | — | Public videos. |
| PeerTube (framatube.org) | Experimental | ✓ | ✓ | Other PeerTube instances are handled as Generic. |
| Any other site | Experimental (Generic) | — | — | Tried with yt-dlp's generic extractor; works for many pages with embedded video. |

The ✓ columns show what the source offers and what EmberGrab passes through. They are not yet verified (see the levels above).

## Verification log

| Date | yt-dlp | What was checked | Result |
|---|---|---|---|
| 2026-12-06 | 2026.12.06 (+ Deno 2.9.8) | YouTube: Blender *Big Buck Bunny* — smallest video into MKV (AV1 + AAC, stream copy), and audio to MP3 128 kbps | ✓ |
| 2026-12-06 | 2026.12.06 | YouTube Mix from a `watch?v=…&list=RDMM…` link → public Mix (50 items) → first 2 items into `Playlists/<Mix title>/01 - …` | ✓ |
| 2026-12-06 | 2026.12.06 | YouTube private playlist → clear "private" message | ✓ |
| 2026-12-06 | 2026.12.06 | Internet Archive: *BigBuckBunny_124* → MKV | ✓ |
| 2026-12-06 | 2026.12.06 | Vimeo: Blender *Big Buck Bunny* → "login required" | ✗ (site needs an account) |
| 2026-12-06 | — | Component installer: yt-dlp and Deno from the live GitHub releases, SHA-256 checked | ✓ |

Repeat these checks with `cargo test -p embergrab-engine --test live_sites -- --ignored --nocapture` (see [TESTING.md](TESTING.md)).

## What EmberGrab will never do

- Bypass DRM, encryption, paywalls, logins, age gates, geo-blocking or any other access control. DRM-only media is detected and refused with a clear message.
- Use your browser cookies or account credentials.
- Download live streams (not supported yet).

## Verifying a source

See [TESTING.md](TESTING.md#manual-testing). Use openly licensed content (for example Blender open movies or public-domain items on the Internet Archive), and record the date, the yt-dlp version and what was checked here when a level changes.
