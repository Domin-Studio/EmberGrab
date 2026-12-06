# Security

## Reporting a vulnerability

Please **don't open a public issue** for security problems. Report them privately through GitHub's **Security → Report a vulnerability** form on this repository. Include steps to reproduce, the affected version and the impact. You should get a reply within 7 days.

Security fixes go into the latest release only, while the project is in 0.x.

## Security model

EmberGrab handles untrusted input — links, web pages, remote files and the output of external tools — so it defends in layers.

**Network (SSRF)**
- Only `http` and `https` links are accepted, and links with embedded credentials are refused.
- Private, loopback, link-local, multicast and other non-public addresses are refused by default. This is checked on the URL and **again after DNS resolution** by a guarded resolver, so a public name that resolves to `127.0.0.1` or `192.168.x.x` is blocked too. Users can allow local network targets in Settings.
- Redirects are checked hop by hop against the same policy, and HTTPS→HTTP downgrades are refused. Requests have connect and read timeouts.

**External processes (injection)**
- yt-dlp, FFmpeg and Deno are started directly with argument lists, never through a shell.
- yt-dlp always gets `--ignore-config --no-plugin-dirs`, so user or system config files and plugins can't change its behaviour. The URL comes after `--`, so it can never be read as an option. Subtitle language codes are checked against a whitelist pattern.
- Every process runs in a Windows Job Object with kill-on-close, so no process outlives EmberGrab.

**Files (path traversal)**
- Titles from websites are never used as paths directly. Names are sanitised: path separators, control and reserved characters, and reserved Windows device names (`CON`, `NUL`, …) are handled, and length is limited.
- Final paths are checked to stay inside the chosen output folder. Existing files are never overwritten; a unique name is chosen instead.
- Downloads happen in a per-job temp folder and are validated with FFprobe before being moved into place.

**Components**
- yt-dlp, FFmpeg and Deno are downloaded only from fixed GitHub release URLs (redirects limited to GitHub's own hosts), verified against the published SHA-256 checksums, and swapped into place atomically. Nothing is installed or updated without the user clicking.

**Privacy**
- No telemetry, analytics, crash reporting or accounts. The only network traffic is to the links you analyse or download, their thumbnails, GitHub (component installs, and the optional update check), and whatever yt-dlp needs to read the page.
- Clipboard pick-up only runs while EmberGrab's window has focus, only reacts to web links, and can be turned off in Settings.
- Logs stay on your computer.

## Out of scope

EmberGrab does not try to bypass DRM, paywalls or other access controls. Reports asking for that will be closed.
