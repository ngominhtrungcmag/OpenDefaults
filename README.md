# OpenDefaults

A free, open-source, cross-platform default application manager for Windows, macOS and Linux.

> Manage what opens your files and links, in one place.

**Status: Planning — pre-alpha.** This repository describes a proposed product; no working desktop application or CLI is available yet.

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
| Discover apps and query defaults | Planned | Planned | Planned |
| Change defaults | User-guided system UI | NSWorkspace, with OS confirmation where required | XDG/GIO |
| Bulk apply/restore | Guided, verify each change | Subject to OS confirmation and type support | Per MIME type, subject to desktop environment |
| Portable profiles | Planned | Planned | Planned |

Windows protected user choices must never be bypassed. Backups represent observed configuration, not a guarantee of automatic restore.

## Proposed stack

Rust core and CLI (Clap), Tauri 2 desktop shell, React + TypeScript, Tailwind CSS, shadcn/ui, Lucide, Zustand, Serde, SQLite for history/backups, Tokio where appropriate, windows-rs, objc2/AppKit, XDG/GIO and GitHub Actions.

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

MIT is the proposed license; the repository owner should confirm licensing before public distribution.

## Getting started

```bash
git clone https://github.com/ngominhtrungcmag/OpenDefaults.git
cd OpenDefaults
```

Start with the architecture, platform limitations and roadmap. Build commands will be documented once the application scaffold exists.

No telemetry, privileged background service, or automatic system modifications are planned by default.
