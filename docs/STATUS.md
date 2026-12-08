# Implementation status

## v0.1 Core Foundation

The five-crate Rust workspace and read-only CLI are implemented.

The workspace declares Rust edition 2021 and `rust-version = "1.80"`. The results below are from `rustc 1.99.0` on macOS 27.3 ARM64.

| Crate | Implemented |
|---|---|
| `crates/core` (`opendefaults-core`) | Domain contracts `AssociationKey`, `ApplicationRef`, `ObservedAssociation`, `Capability`, `PlatformCapabilities`, `ChangePlan`, `ChangeResult`, `ChangeOutcome`, `DoctorReport` and `CoreError`. Includes `PlatformAdapter`, `OpenDefaultsService`, a curated catalog of well-known types and portable aliases, and `redact_home_path`. `MockPlatformAdapter` is gated by `#[cfg(any(test, feature = "test-support"))]`. |
| `crates/platform-macos` (`opendefaults-platform-macos`) | Read-only discovery and association queries using `objc2`, `objc2-foundation`, `objc2-app-kit` (`NSWorkspace`), `objc2-uniform-type-identifiers` (`UTType`) and `plist` (`Info.plist` parsing). A compile stub covers other targets. |
| `crates/platform-linux` (`opendefaults-platform-linux`) | Pure-Rust XDG MIME Apps Spec parsing, with `mimeapps.list` precedence across `XDG_CONFIG_HOME`, `XDG_CONFIG_DIRS`, `XDG_DATA_HOME`, `XDG_DATA_DIRS` and `XDG_CURRENT_DESKTOP`, plus `.desktop` parsing and `globs2` lookup. The live `LinuxAdapter` is gated by `#[cfg(target_os = "linux")]`, with a stub for other targets. |
| `crates/platform-windows` (`opendefaults-platform-windows`) | Pure-Rust association resolution uses shell-confirmed defaults from `IApplicationAssociationRegistration::QueryCurrentDefault` and treats unconfirmed Registry ProgIDs as insufficient to establish an effective default. Compatible apps are discovered through `OpenWithProgids` and `RegisteredApplications`. The capability model describes a future guided flow via `ms-settings:defaultapps`. The live `WindowsAdapter` uses the `windows` crate under `#[cfg(target_os = "windows")]`, with a stub for other targets. |
| `crates/cli` (`opendefaults-cli`) | The Clap-based `opendefaults` binary shares `opendefaults-core` and supports `apps list`, `associations list`, `get <key> [--compatible]`, `set <key> <app> [--dry-run]`, `doctor` and `--json`. Exit codes are `0` success, `1` failed, `2` invalid input, `3` partial/pending and `4` unsupported. |

`set --dry-run` previews a plan using observed data. `set` without `--dry-run` exits with code `4`. `apply_change` and `open_system_settings` return `Unsupported`. Windows `UserChoice` stays untouched and UCPD stays in effect.

## Verification

The workspace checks below ran after final integration.

| Command | Result |
|---|---|
| `cargo fmt --check` | Passed |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed |
| `cargo test --workspace` | 35 passed, 0 failed. Core 10, macOS 4 (including a native read-only smoke test), Linux 5 fixture tests, Windows 8 fixture tests and CLI 8 integration tests. |

The following CLI smoke tests ran against real macOS data using `cargo run -p opendefaults-cli --`.

| Arguments | Result |
|---|---|
| `doctor` | Reported `MacOs Version 27.3 (Build 26C60)` and discovered 124 application bundles. |
| `apps list`, `associations list`, `get .md --compatible`, `get https --json`, `set .md vscode --dry-run` | All succeeded. |

The Windows and Linux fixture tests passed, and cross-target Clippy checks ran during development. Native Windows COM and Registry queries and native Linux desktop-session behavior still require smoke tests on their respective hosts or CI runners to meet the [v0.1 roadmap exit criteria](ROADMAP.md).

## Remaining work

| Area | Status |
|---|---|
| Product, architecture, UI and roadmap | Documented proposal |
| UI Design Kit | v1.0 includes editable SVG mockups, design tokens and an offline HTML demo. Browser QA is pending. |
| Desktop GUI and write/guided flows (v0.2) | Planned. The desktop app will use Tauri 2, React, TypeScript, Tailwind CSS and shadcn/ui in `apps/desktop`. |
| Profiles and backups (v0.4) | Planned |
| History, Default Guard and tray (v0.5) | Planned |
| CI and installers (v1.0) | Planned |
| Optional MCP (v1.1) | Planned |
| License | MIT proposed, owner confirmation pending |

The next milestone is v0.2, with the desktop GUI, search, app selection and OS-supported change flows.
