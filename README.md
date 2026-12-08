# OpenDefaults

A free, open-source, cross-platform default application manager for Windows, macOS and Linux.

> Manage what opens your files and links, in one place.

**v0.1 Core Foundation.** The read-only CLI is available from source and smoke-tested on macOS. Native Windows and Linux smoke tests are pending. The desktop GUI is planned for v0.2.

## Product vision

OpenDefaults brings file associations, default applications and URL protocol handlers into a single modern, offline-first desktop application. It is designed for individual users, developers and people migrating to a new computer. No account or paid service is required by the proposed design.

### Planned capabilities

- Browse, search and filter file extensions, content types, installed applications and protocol handlers.
- Inspect the current default and compatible alternatives.
- Change defaults using supported OS mechanisms; guide users through system settings when necessary.
- Batch change plans, preview, verification and partial failure reporting.
- Reusable profiles, backups, restore and cross-platform migration.
- CLI for automation and machine setup.
- Optional change monitoring, history and system tray.
- Future optional MCP integration for AI-assisted inspection and configuration proposals.

## Platform approach

| Capability | Windows | macOS | Linux |
|---|---|---|---|
| Discover apps and query defaults | Implemented, native smoke test pending | Implemented, native smoke test passed | Implemented, native smoke test pending |
| Change defaults (planned) | User-guided system UI | NSWorkspace, with OS confirmation where required | XDG/GIO |
| Bulk apply/restore (planned) | Guided, verify each change | Subject to OS confirmation and type support | Per MIME type, subject to desktop environment |
| Portable profiles | Planned | Planned | Planned |

Windows protected user choices must be respected. Backups will represent observed configuration, and automatic restore will depend on OS capabilities.

## Proposed stack

v0.1 uses a shared Rust core, a Clap CLI, Serde and read-only adapters using windows-rs, objc2/AppKit and XDG MIME Apps parsing. The proposed stack includes a Tauri 2 desktop shell, React + TypeScript, Tailwind CSS, shadcn/ui, Lucide, Zustand, SQLite for history and backups, Tokio where appropriate, GIO and GitHub Actions.

## Documentation

- [Product requirements](docs/PRODUCT.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Platform limitations](docs/PLATFORM-LIMITATIONS.md)
- [UI/UX design](docs/UI-UX.md)
- [CLI and profile format](docs/CLI-PROFILES.md)
- [Roadmap](docs/ROADMAP.md)
- [Implementation status](docs/STATUS.md)
- [Development and testing](docs/DEVELOPMENT.md)
- [AI agent instructions](AGENTS.md)

## UI design kit

[Design Kit v1.0](design/README.md) · [Interactive HTML prototype](design/prototype/index.html) (clone and open locally) · [Editable SVG mockups](design/mockups/README.md).

## License

MIT remains the proposed license pending repository owner confirmation before public distribution.

## Getting started

Install stable Rust, then run the CLI from the repository root.

```bash
git clone https://github.com/ngominhtrungcmag/OpenDefaults.git
cd OpenDefaults
cargo run -p opendefaults-cli -- --help
cargo run -p opendefaults-cli -- doctor
cargo run -p opendefaults-cli -- apps list
cargo run -p opendefaults-cli -- associations list
cargo run -p opendefaults-cli -- get .md --compatible
cargo run -p opendefaults-cli -- get https --json
cargo run -p opendefaults-cli -- set .md vscode --dry-run
```

Use `set --dry-run` to preview a plan for an installed app. In v0.1, `set` without `--dry-run` exits with code `4` (unsupported). Workspace build commands are in [Development and testing](docs/DEVELOPMENT.md).

No telemetry, privileged background service, or automatic system modifications are planned by default.
