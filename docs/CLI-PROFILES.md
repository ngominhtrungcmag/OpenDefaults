# Proposed CLI and portable profiles
GUI and CLI share the same Rust core and capability checks. Commands below are planned, not implemented.
```bash
opendefaults apps list
opendefaults associations list
opendefaults get .md
opendefaults set .md vscode
opendefaults backup create
opendefaults export --format yaml
opendefaults profile apply developer --dry-run
opendefaults profile apply developer
opendefaults doctor
```
Support JSON output, useful exit codes (success, partial/pending, invalid input, unsupported, failed), explicit confirmation for bulk mutation, no hidden elevation. Dry-run is read-only. A guided action is not success until verified.
## Profile schema v1
```yaml
name: Developer Profile
version: 1
associations:
  - extensions: [md, json, yaml, xml]
    application: vscode
  - extensions: [cs, csproj, sln]
    application: rider
  - extensions: [sql]
    application: datagrip
```
Resolve aliases via catalog of platform-specific bundle IDs, ProgIDs/registered application identities and desktop entry IDs; verify against installed apps, do not assume identifiers. Support explicit overrides and protocol entries. Validate schema, reject unsupported versions and duplicate conflicts, never install apps silently. Export observed snapshots separately from desired profiles; preserve native identity, OS and timestamp. Restore through same plan/apply/verify flow. JSON/YAML/TOML import/export planned; no secrets or executable commands in profiles.
