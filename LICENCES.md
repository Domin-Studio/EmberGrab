# Licences

## EmberGrab

EmberGrab's own source code is dual-licensed under the **MIT** ([LICENSE-MIT](LICENSE-MIT)) or **Apache-2.0** ([LICENSE-APACHE](LICENSE-APACHE)) licence, at your option. The EmberGrab name and flame logo (`assets/brand/`) belong to Domin-Studio.

## External components (separate programs)

EmberGrab doesn't bundle these in its source or binary. It downloads them on first use from their official releases and runs them as **separate processes**. They are not linked into EmberGrab, so their licences apply to those programs only.

| Component | Source | Licence |
|---|---|---|
| yt-dlp | <https://github.com/yt-dlp/yt-dlp> (official release `yt-dlp.exe`) | [Unlicense](https://github.com/yt-dlp/yt-dlp/blob/master/LICENSE) (public domain). The Windows executable also contains Python and other libraries under their own licences, listed in yt-dlp's `THIRD_PARTY_LICENSES.txt`. |
| FFmpeg / FFprobe | <https://github.com/BtbN/FFmpeg-Builds> (win64 GPL build) | [GPL-3.0-or-later](https://www.gnu.org/licenses/gpl-3.0.html). Source: <https://ffmpeg.org/download.html>. These builds include GPL libraries such as x264 and x265. |
| Deno | <https://github.com/denoland/deno> | [MIT](https://github.com/denoland/deno/blob/main/LICENSE.md) |

If you distribute EmberGrab together with these programs, you must follow their licences (for FFmpeg's GPL build, that includes offering the corresponding source).

## Rust dependencies

EmberGrab is built on open-source crates, mostly under MIT and/or Apache-2.0, with a few under similar permissive licences (BSD, ISC, Zlib, Unicode-3.0). Main ones:

| Crate | Licence |
|---|---|
| egui, eframe, egui_extras | MIT OR Apache-2.0 |
| egui-phosphor ([Phosphor Icons](https://phosphoricons.com)) | MIT |
| tokio, reqwest, hyper, url, serde, serde_json | MIT (or MIT OR Apache-2.0) |
| rustls, aws-lc-rs | Apache-2.0 OR ISC OR MIT / ISC AND (Apache-2.0 OR ISC) |
| rusqlite (bundled SQLite) | MIT; SQLite is public domain |
| image, zip, sha2, directories, chrono, tracing | MIT OR Apache-2.0 |
| arboard, rfd | MIT OR Apache-2.0 / MIT |

For a complete, exact list generated from `Cargo.lock`:

```powershell
cargo install cargo-about --locked
cargo about generate about.hbs > third-party-licences.html
```

## Fonts

- **Segoe UI** is used when it's installed on Windows. EmberGrab reads it from the system fonts folder and doesn't redistribute it.
- egui's built-in fallback fonts (Ubuntu-Light under the Ubuntu Font Licence, Hack under MIT, Noto Emoji and Emoji Icon Font under OFL-1.1/MIT) and the Phosphor icon font (MIT) are compiled into the app.
