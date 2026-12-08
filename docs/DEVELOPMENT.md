# Development and testing

## Rust workspace

Install stable Rust with rustfmt and Clippy. The workspace declares edition 2021 and `rust-version = "1.80"`. Final integration tests used Rust 1.99.0 on macOS 27.3 ARM64.

Run these commands from the repository root.

```bash
cargo build --workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Run the CLI

```bash
cargo run -p opendefaults-cli -- --help
cargo run -p opendefaults-cli -- doctor
cargo run -p opendefaults-cli -- apps list
cargo run -p opendefaults-cli -- associations list
cargo run -p opendefaults-cli -- get .md --compatible
cargo run -p opendefaults-cli -- get https --json
cargo run -p opendefaults-cli -- set .md vscode --dry-run
```

Use an installed app recognized by the CLI for the dry-run example. v0.1 is read-only, so `set` without `--dry-run` exits with code `4` (unsupported). The `doctor` diagnostics redact the user’s home directory as `~`.

## Native test coverage

The workspace suite includes a real read-only macOS smoke test, Linux and Windows fixture tests, and CLI integration tests. The CLI smoke tests also ran against real macOS data. Cross-target Clippy checks ran for Linux and Windows during development. Native Windows COM and Registry queries and native Linux desktop-session behavior still need smoke tests on their respective hosts or CI runners. See the [verification results](STATUS.md#verification).

## Planned desktop and release checks

The desktop scaffold will add frontend lint, type checks, tests and builds, plus a Tauri build. Record supported versions in CI and lockfiles. Set up Node LTS and install the [Tauri 2 platform prerequisites](https://v2.tauri.app/start/prerequisites/).

The planned CI matrix covers Windows, macOS and Linux. Run smoke tests on each native OS. Cover discovery, absent apps, unsupported content types, shared type mapping, stale plans, permission denial, user cancellation, partial apply, read-back mismatch, profile schema migration and backup restoration as those features land.

Keep CI runner defaults intact unless a test uses an isolated fixture or explicitly opts in. Verify real setting changes with native read-back. For manual change tests, use disposable accounts or VMs, record the initial state and restore it through supported mechanisms. Keep user data local and redact private paths in diagnostics.

Plan Windows installers, macOS DMG/app and Linux AppImage/deb packages as appropriate. Check signing, notarization and update integrity before release.
