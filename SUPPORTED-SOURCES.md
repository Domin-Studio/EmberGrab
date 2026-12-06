# Supported sources

EmberGrab only calls a site **Tested** after it has been verified end to end: analysis, quality choice, video download, audio download and the resulting file. Until then, a site is listed honestly as **Experimental**. The app shows the level next to every analysed link.

| Level | Meaning |
|---|---|
| **Tested** | Verified end to end with real downloads. |
| **Partial** | Common cases verified; some URL types or features are not. |
| **Experimental** | Recognised and handled by the extraction engine (yt-dlp), but not yet verified by EmberGrab. It may work, or the site may have changed. |

## Current status (0.1.0)

| Source | Level | Playlists | Subtitles | Notes |
|---|---|---|---|---|
| Direct media links (`.mp4`, `.mkv`, `.webm`, `.mp3`, `.m4a`, `.flac`, …) | **Tested** | — | — | Downloaded by EmberGrab's own HTTP downloader with resume. Verified by the automated test suite against a local server (complete download, reconnect, pause/resume, changed-file restart). |
| HLS/DASH manifests (`.m3u8`, `.mpd`) | Experimental | — | — | Unencrypted streams only. |
| YouTube | Experimental | ✓ | ✓ | Public videos, Shorts and playlists. Needs Deno for full format access. Private, members-only and age-restricted videos are not supported. |
| Vimeo | Experimental | ✓ | ✓ | Public videos and showcases. Password-protected and paid videos are not supported. |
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
| Internet Archive | Experimental | ✓ | — | Public items. |
| Streamable | Experimental | — | — | Public videos. |
| PeerTube (framatube.org) | Experimental | ✓ | ✓ | Other PeerTube instances are handled as Generic. |
| Any other site | Experimental (Generic) | — | — | Tried with yt-dlp's generic extractor; works for many pages with embedded video. |

The ✓ columns show what the source offers and what EmberGrab passes through. They are not yet verified (see the levels above).

## What EmberGrab will never do

- Bypass DRM, encryption, paywalls, logins, age gates, geo-blocking or any other access control. DRM-only media is detected and refused with a clear message.
- Use your browser cookies or account credentials.
- Download live streams (not supported yet).

## Verifying a source

See [TESTING.md](TESTING.md#manual-testing). Use openly licensed content (for example Blender open movies or public-domain items on the Internet Archive), and record the date, the yt-dlp version and what was checked here when a level changes.
