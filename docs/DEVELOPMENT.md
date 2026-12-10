# Development and testing

## Workspace checks

Install stable Rust with rustfmt and Clippy. The Rust workspace declares edition 2021 and `rust-version = "1.80"`. The Tauri crate declares Rust 1.92. For the desktop, install Node.js LTS, pnpm, and the [Tauri 2 platform prerequisites](https://v2.tauri.app/start/prerequisites/). Run commands from the repository root.

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
```

With the Rust targets installed, run the cross-target Clippy checks used for v0.3.

```bash
cargo clippy --locked -p opendefaults-platform-linux -p opendefaults-cli --target x86_64-unknown-linux-musl --all-targets -- -D warnings
cargo clippy --locked -p opendefaults-platform-windows -p opendefaults-cli --target x86_64-pc-windows-msvc --all-targets -- -D warnings
```

```bash
pnpm --dir apps/desktop install --frozen-lockfile
pnpm --dir apps/desktop lint
pnpm --dir apps/desktop typecheck
pnpm --dir apps/desktop test
pnpm --dir apps/desktop build
cargo test --locked -p opendefaults-desktop
```

Start the native desktop app with `pnpm --dir apps/desktop tauri dev`. Record browser checks with fixture IPC separately from native WebView checks. See the [verification matrix](STATUS.md#verification) for results and pending coverage.

## Continuous integration

`.github/workflows/ci.yml` runs on pushes to `main` and on pull requests. The Rust job runs `cargo fmt --check`, Clippy with `-D warnings` and `cargo test --workspace` on macOS, Ubuntu and Windows. The frontend job runs install, lint, typecheck, test and build for `apps/desktop` on Ubuntu. CI does not run the native acceptance checks below, the cross-target Clippy checks or a Tauri bundle build.

## CLI read-only checks

```bash
cargo run -p opendefaults-cli -- doctor
cargo run -p opendefaults-cli -- apps list
cargo run -p opendefaults-cli -- associations list
cargo run -p opendefaults-cli -- get .txt --compatible
cargo run -p opendefaults-cli -- get https --json
cargo run -p opendefaults-cli -- set .txt 'CANDIDATE_NATIVE_ID' --dry-run
```

Replace `CANDIDATE_NATIVE_ID` with an available candidate from `get .txt --compatible`. Use `get text/plain --json` on Linux and macOS to inspect a MIME key. The CLI prompts for guided plans and plans with multiple affected keys unless `--yes` is supplied. A single-key direct write can proceed without a CLI prompt. Keep `--dry-run` for read-only work. The `doctor` command redacts the user's home path.

## Native acceptance on disposable hosts

Use a logged-in disposable account or VM with two compatible handlers for each tested key. Take a restorable snapshot before changing defaults. Record host OS, build, architecture, initial native IDs, plan scope and read-back results. Run one change at a time. Confirm the original observations after restoring. If the original state had no usable default or used inherited configuration, restore the snapshot to recover that state exactly.

### Linux XDG and GIO

Run the read-only adapter smoke on Linux. Run the CLI and GIO comparisons as the same non-root user in a logged-in desktop session with the same XDG environment.

```bash
cargo test --locked -p opendefaults-platform-linux native_xdg_read_only_smoke
gio --version
cargo run -p opendefaults-cli -- get text/plain --compatible --json
gio mime text/plain
cargo run -p opendefaults-cli -- get https --compatible --json
gio mime x-scheme-handler/https
```

1. Record the distribution, desktop environment, GIO version, and the default desktop IDs from both tools. Record fallback-only observations and disagreements explicitly. The smoke test covers native XDG files and can run without GIO or a desktop session.
2. In the desktop app, preview an alternative on the `.txt` row if it resolves to `text/plain`. Review the affected keys and XDG destination, cancel, and repeat both reads to check the original handler. Repeat for the HTTPS row. If the extension mapping is ambiguous, use the explicit MIME in the CLI and record the unsupported desktop preview.
3. For a read-only explicit-MIME preview, use `cargo run -p opendefaults-cli -- set text/plain 'CANDIDATE_DESKTOP_ID' --dry-run`. Use `https` for the scheme. For each supported write, reopen the desktop preview and review its scope. Before the first write to each previewed XDG destination, record whether the file exists and save its original contents if present. Select **Confirm**, then compare fresh CLI and GIO reads. Record an XDG `Verified` result and GIO agreement separately.
4. Restore the disposable snapshot for exact cleanup. Repeat the CLI and GIO reads to check the original default for each key. Check that each recorded XDG destination has its original contents or is absent if it did not exist before the test.

### Windows Default Apps

Run the native read-only test and record the Shell observations for `.txt` and HTTPS.

```powershell
cargo test --locked -p opendefaults-platform-windows reads_shell_defaults_and_per_association_candidates
cargo run -p opendefaults-cli -- get .txt --compatible --json
cargo run -p opendefaults-cli -- get https --compatible --json
```

1. In the desktop app, open a `.txt` or HTTPS row and choose an available candidate to preview. Cancel the preview and confirm the CLI still observes the baseline. Reopen the preview and select **Open Windows Settings**. Check for **Pending user action**. Close Settings without making a selection and use **Verify**. Record the unchanged Shell observation and the unverified outcome.
2. Reopen the guided flow. In **Settings → Apps → Default apps**, search for the file type or link type and choose the previewed app for that key. Complete any Windows confirmation, then return and click **Verify**. Re-run the corresponding CLI read. Require a matching reliable Shell identity for `Verified` and retain the diagnostic for an `Unknown` result.
3. Restore each recorded original in Default Apps for the same key. Re-run the CLI reads and compare them with the baseline. If the original association cannot be selected, restore the VM snapshot. Use Windows Settings for changes to protected associations.

### macOS NSWorkspace

Run in a graphical login session. Save the baseline for `.txt` and HTTPS and compare the extension with its explicit MIME query.

```bash
cargo test --locked -p opendefaults-platform-macos discovers_apps_and_inspects_real_defaults_read_only
cargo run -p opendefaults-cli -- get .txt --compatible --json
cargo run -p opendefaults-cli -- get text/plain --json
cargo run -p opendefaults-cli -- get https --compatible --json
```

1. Preview an alternative for `.txt` in the desktop app. Record the resolved UTType and affected extensions. Cancel the preview and repeat the read. Reopen, select **Confirm**, and decline the NSWorkspace consent prompt if macOS presents one. Record the outcome and read back the original handler. If macOS skips the prompt, record OS cancellation as unexercised and restore any change before continuing.
2. Repeat the preview and confirm, accepting the OS prompt if one appears. Record the result and check the fresh bundle ID using the CLI. If the app shows **Change requested**, wait for OS completion and use **Verify**. Repeat for HTTPS, checking the scheme scope.
3. Preview and confirm the recorded original bundle for each changed key, completing any OS prompt. Confirm the original bundle IDs with fresh CLI reads. Restore the snapshot if the original handler cannot be selected.
