# Developing EmberGrab

## Repository layout

```
crates/
  embergrab-core/     Pure logic, no I/O: URL policy, site registry, yt-dlp argument
                      building and output parsing, format planner, error classification,
                      file naming, settings. Easy to unit-test.
  embergrab-engine/   Everything that touches the outside world: download manager,
                      native HTTP downloader, yt-dlp and FFmpeg processes, component
                      installer, SQLite store, thumbnails. Runs on its own Tokio runtime.
  embergrab-app/      The desktop UI (eframe/egui). Binary name: `embergrab`.
assets/brand/         Logo artwork (SVG).
docs/                 Research notes and images used by the docs.
```

The dependency direction is strictly `app → engine → core`. The UI never does I/O on its own thread: it sends `Command`s to the engine and drains `Event`s every frame (see [ARCHITECTURE.md](ARCHITECTURE.md)).

## Everyday commands

```powershell
cargo fmt --all                                  # format (max width 110, see rustfmt.toml)
cargo clippy --workspace --all-targets           # lints — must be warning-free
cargo test --workspace                           # all tests
cargo run -p embergrab                           # run the app (debug)
```

CI runs the same `fmt --check`, `clippy -D warnings` and tests on Windows, plus a dependency audit.

## Conventions

- **Edition 2024**, minimum Rust 1.95.
- `unwrap()`, `todo!()` and `dbg!()` are warned against in non-test code (workspace lints). Return errors, and keep `unwrap` for tests.
- Errors shown to users come from `embergrab_core::errors::ErrorKind::message()`: plain language, no jargon, and they say what to do next. Technical detail goes into `Failure::detail` and the logs.
- **Every external process call** goes through `embergrab_engine::process`, so it runs in a Windows Job Object (killed with the app) and never opens a console window.
- **Every network request** goes through `embergrab_engine::net::client`, which enforces the SSRF policy (no private or loopback targets unless the user allows them, and no HTTPS→HTTP downgrades on redirects).
- yt-dlp is always called with `--ignore-config --no-plugin-dirs`, and the URL goes after `--`.
- Never claim a site works without testing it: support levels live in `embergrab-core/src/sources.rs` and are mirrored in [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md).
- No plugins or extension loading. Site support is built in.

## UI

The UI copies the layout of a classic grabber on purpose: a wordmark, tabs, a status banner, a link field, Format/Quality dropdowns and a big button, the downloads table, then actions for the selected row. Colours and fonts live in `crates/embergrab-app/src/theme.rs`, and shared widgets in `widgets.rs`. Each tab is an `impl App` block in `src/pages/`.

## Adding a site

1. Add a `src!(…)` entry to `SOURCES` in `crates/embergrab-core/src/sources.rs`, with its domains, whether it has playlists, subtitles or needs a JS runtime, and honest notes. New sites start as `Experimental`.
2. Add identification tests in the same file.
3. Test real public URLs by hand, then raise the level and document what you tested in [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md).

## Contributing

Open an issue first for larger changes. Keep pull requests focused, run `fmt`, `clippy` and the tests, and add tests for new logic. By contributing you agree that your contribution is licensed under MIT OR Apache-2.0, like the rest of the project.
