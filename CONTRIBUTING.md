# Contributing to EmberGrab

Thanks for helping! EmberGrab is a small project, so a few simple rules keep it manageable.

## Reporting a problem

Open an issue with the **Bug report** template. The most useful things to include:

- the EmberGrab version (Settings → About) and your Windows version
- the link you used, if it's public
- what you expected and what happened, including the exact message
- the log file, from Settings → About → **Open logs**. Remove anything private first.

Security problems go through the private form instead; see [SECURITY.md](SECURITY.md).

## Asking for a site

Use the **Site request** template. EmberGrab only supports sites that work **without an account** and **without bypassing DRM, paywalls or other access controls**. Requests that need either will be closed.

## Changing code

1. For anything bigger than a small fix, open an issue first so we can agree on the approach.
2. Fork the repository and create a branch from `main`.
3. Follow [DEVELOPMENT.md](DEVELOPMENT.md) for the layout and conventions, and [BUILDING.md](BUILDING.md) to build.
4. Before you open a pull request, run:

   ```powershell
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

5. Add tests for new logic. If you change how a site works, run the live tests ([TESTING.md](TESTING.md#live-tests-opt-in)) and update [SUPPORTED-SOURCES.md](SUPPORTED-SOURCES.md).
6. Keep pull requests focused. Describe what changed and how you tested it, and include a screenshot for UI changes.

## Ground rules

- No telemetry, ads, accounts, browser-cookie access or DRM circumvention, ever.
- No plugin or extension loading. Site support is built in.
- Messages shown to users are plain language and say what to do next.
- Never commit downloaded media, build output or personal data.

## Licence

By contributing, you agree that your contribution is licensed under MIT OR Apache-2.0, like the rest of EmberGrab.
