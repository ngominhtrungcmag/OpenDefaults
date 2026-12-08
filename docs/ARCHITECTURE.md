# Proposed architecture
Desktop: Tauri 2 + React/TypeScript + shadcn/ui + Tailwind + Lucide + Zustand. Rust core shared with Clap CLI. Serde for serialization; SQLite for local history and snapshots; Tokio only where useful. Platform adapters: windows-rs, objc2/objc2-app-kit, XDG/GIO. GitHub Actions for CI.
```mermaid
flowchart TD
 GUI[Tauri desktop] --> CORE[Rust core]
 CLI[Clap CLI] --> CORE
 MCP[Future MCP] --> CORE
 CORE --> C[Discovery / associations / profiles / backup / monitoring]
 C --> P[Platform adapter interface]
 P --> W[Windows: Win32 / COM / settings]
 P --> M[macOS: NSWorkspace / UTType]
 P --> L[Linux: XDG / GIO]
 C --> DB[Local SQLite]
```
## Proposed workspace
```text
apps/desktop/{src,src-tauri}
crates/{core,platform-windows,platform-macos,platform-linux}
crates/{application-catalog,profile-manager,backup-manager,change-monitor,cli,mcp-server}
profiles/
assets/
tests/
docs/
.github/workflows/
AGENTS.md
Cargo.toml
README.md
LICENSE
```
Do not create empty crates merely to match the diagram; split modules when useful.
## Core contracts
AssociationKey: extension, native content type or protocol; include role where applicable. ApplicationRef: portable alias plus platform-native identity, name, availability and supported types. ObservedAssociation: key, observed handler, source, timestamp, confidence. Capability: read, direct write, guided write, unsupported. ChangePlan: desired handler, observed before value, native affected keys, capability, warnings. ChangeResult: requested/pending-user/verified/failed/unsupported/conflict/unknown; observed after value and error details.
Adapter operations: list_apps, list_associations, get_default, compatible_apps, capabilities, plan_change, apply_change, verify, open_system_settings. Use platform-gated implementations and mock adapters in tests. Keep OS-specific data out of portable profile logic.
## Apply flow
Resolve alias -> query current state -> preview and confirm -> recheck precondition -> invoke supported OS mechanism -> read back -> record result. Serialize conflicting mutations. No shell interpolation; validate identifiers and paths. Keep Tauri command allowlist narrow. No arbitrary command execution from frontend or MCP.
