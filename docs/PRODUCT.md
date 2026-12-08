# Product requirements
## Vision
Free offline-first desktop manager for file associations, default apps and URL schemes on Windows, macOS and Linux. No account, paid service or telemetry by default. Target developers, designers, content creators, office users and machine migration.
## Feature priorities
| Priority | Modules |
|---|---|
| P0 | Dashboard, file types, applications, protocols, search and filters, query and guided change |
| P1 | Bulk plans, profiles, backup/restore, CLI, JSON/YAML/TOML import/export |
| P2 | History, Default Guard, migration, system tray |
| P3 | Optional MCP server |
## User journeys
1. Search .md, see the observed default and installed compatible apps, choose an app, preview change, apply or follow OS instructions, refresh and verify.
2. Select multiple extensions, preview affected content types and conflicts, confirm, apply supported actions and show per-item outcomes.
3. Export a profile from one machine, resolve portable application aliases on another, review missing apps and ambiguous mappings, apply only confirmed items.
4. Detect a changed default, review previous/current values, accept or request restoration.
## Acceptance
No fake success: requested, pending user action, verified, failed, unsupported and unknown are distinct. Never claim successful change without read-back. Preserve unrelated settings. Support keyboard navigation and accessible feedback. Show explicit unsupported capabilities. No destructive mass restore without preview. No privileged service by default.
