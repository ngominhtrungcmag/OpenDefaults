# OpenDefaults

A free, open-source, cross-platform default application manager for Windows, macOS and Linux.

> Manage what opens your files and links, in one place.

The desktop app and CLI are available from source. The v0.3 adapter changes are implemented, with native read-only checks completed on macOS ARM64. Native Windows and Linux checks and interactive change acceptance remain pending. [Implementation status](docs/STATUS.md)

## Product vision

OpenDefaults brings file associations, default applications and URL protocol handlers into a single modern, offline-first desktop application. It is designed for individual users, developers and people migrating to a new computer. No account or paid service is required by the proposed design.

### Available from source

- Browse and search file types, installed applications and URL protocol handlers.
- Inspect observed defaults and available alternatives for an association.
- Preview one association change at a time, including shared native types. Confirm in the desktop app and verify the result with a fresh OS or XDG read.

### Planned capabilities

- Batch change plans, preview, verification and partial failure reporting.
- Reusable profiles, backups, restore and cross-platform migration.
- CLI profile and migration commands for automation and machine setup.
- Optional change monitoring, history and system tray.
- Future optional MCP integration for AI-assisted inspection and configuration proposals.

## Platform approach

| Capability | Windows | macOS | Linux |
|---|---|---|---|
| Discover apps and query defaults | Shell/COM and read-only Registry discovery | NSWorkspace and UTType | XDG MIME Apps and desktop entries |
| Change one association | Guided through Windows Default Apps | NSWorkspace for supported types and schemes, with OS consent when prompted | Per-user XDG update for a supported MIME type or scheme |

Windows protected user choices stay in effect. See the [platform limits and verification rules](docs/PLATFORM-LIMITATIONS.md).

## Stack

The Clap CLI and Tauri 2 desktop app share a Rust core with typed adapters using windows-rs, objc2/AppKit and XDG MIME Apps parsing. The desktop frontend uses React, TypeScript, Tailwind CSS, Radix UI, Lucide and Zustand.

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
cargo run -p opendefaults-cli -- get .txt --compatible
cargo run -p opendefaults-cli -- get https --json
cargo run -p opendefaults-cli -- set .txt '<installed-native-id>' --dry-run
```

Replace `<installed-native-id>` with an available candidate from `get .txt --compatible`. Keep `--dry-run` for a read-only preview. Without it, `set` can change a supported default or open Windows Default Apps. Desktop setup and verification commands are in [Development and testing](docs/DEVELOPMENT.md).

The app runs locally and requires no account, telemetry or privileged background service.
