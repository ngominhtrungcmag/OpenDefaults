# Implementation status

## v0.3 OS adapters

The v0.3 source milestone hardens the existing desktop and CLI change flows. The desktop uses Tauri 2 and React with native data for app discovery, searchable file types and protocols, and single-association previews. Both entry points use the shared Rust core. Available native candidates can reach preview even when the global inventory misses them. Windows app resolution is scoped to the selected association. Desktop Verify on macOS and Linux checks the native type in the returned observation against the preview.

| Platform | Adapter behavior |
|---|---|
| macOS | NSWorkspace and UTType discovery, confirmed changes for supported types and schemes, scope revalidation and active request tracking. |
| Linux | XDG discovery and per-user MIME changes with scope and destination revalidation, preserved ordered fallbacks, and explicit-default read-back. |
| Windows | Effective defaults from Shell/COM, read-only Registry discovery, guided Default Apps changes, and fresh verification with HRESULT diagnostics when a query fails. |

See [Platform limitations](PLATFORM-LIMITATIONS.md) for supported input, result semantics and platform boundaries. The existing desktop JavaScript package, Tauri config and desktop Rust crate are version `0.2.0`. The shared Rust workspace package version is `0.1.0`. v0.3 describes the implementation milestone and is awaiting release acceptance.

## Verification

| Integrated check | Result |
|---|---|
| Rust formatting, workspace Clippy with warnings denied, and workspace build | Passed |
| Rust workspace tests | 89 passed. CLI 14, core 20, desktop 6, Linux 21, macOS 14, Windows 14. Linux and Windows entries ran as fixture or off-platform tests. The Linux root-only test branch remains unexercised. |
| Linux musl and Windows MSVC cross-target Clippy, including the CLI | Passed on the integrated checkout. |
| Frontend lint, typecheck and build | Passed |
| Frontend Vitest | 29 passed |
| Chrome with fixture IPC | Keyboard preview, cancellation, retry and focus checked at 1200×940 light, 1024×768 dark, and 760×600 light. Native WebView visual acceptance is pending. |

Workspace, frontend and exact cross-target commands are in [Development and testing](DEVELOPMENT.md).

| Host | Native read and preview evidence | Interactive acceptance |
|---|---|---|
| macOS ARM64, 27.3 build 26C60, Rust 1.99.0 | Native read-only test and CLI smoke passed. The CLI reported 124 apps and 28 associations and queried `.txt`, `text/plain`, and `https`. A `.txt` preview left its default unchanged. The `file:` scheme preview reported unsupported. | NSWorkspace consent, cancellation, change verification and restore pending. Intel and oldest supported macOS version pending. |
| Linux | Native XDG smoke and independent GIO comparison pending. | Logged-in desktop change, cancellation, verification and restore pending. |
| Windows | Native Shell/COM and Registry discovery smoke pending. | Default Apps selection, cancellation, verification and restore pending. |

## Remaining work

The [v0.3 roadmap exit criteria](ROADMAP.md) remain pending on the native and interactive rows above. v0.4 core + CLI snapshot backup/restore and JSON profile export/import are implemented and tested only against `MockPlatformAdapter` (see [CLI profiles](CLI-PROFILES.md)); read-only drift (`check <profile>`) and broken-handler (`check --broken`) detection, likewise mock-only; the desktop Backups/Profiles screens (snapshots in the app data dir, file export/import, preview then confirm) are covered by Rust and Vitest tests with fixture IPC only, not exercised in a running Tauri window or on native adapters; no native restore run, YAML/TOML or migration yet. v0.5 History + Undo (core append-only JSON Lines log of the last 1000 applied changes with home paths redacted; recorded by the desktop change flow, restore and CLI `set`/`restore`; `history [--limit N]`, `undo <id> [--dry-run] [--yes]` and a desktop History screen whose Undo opens the normal plan preview) is likewise tested with mock adapters and fixture IPC only. The desktop and CLI share one per-user history file (CLI override: `--history-file`); concurrent appends from two processes can lose an entry during trimming (no file lock yet), and a path-based handler whose home path was redacted cannot be undone. v0.5 Default Guard (opt-in, off by default; baseline snapshot, interval 1–1440 min, on-demand check, settings in `guard.json` in the app config dir) and the tray (Open, Check now, Guard on/off, Quit; closing the window hides to tray only while Guard is on) are covered by Rust unit tests (settings validation, injected-clock scheduling, drift check on the mock adapter) and Vitest with fixture IPC only; the tray, scheduler and close-to-tray were not exercised in a running Tauri window or on native adapters. No notification plugin is added: drift shows in the tray tooltip/menu (tooltips are unsupported on Linux) and an in-app banner whose Review opens the restore preview scoped to drifted keys. Installer and deployment work, and optional MCP remain planned. MIT remains proposed pending owner confirmation.
