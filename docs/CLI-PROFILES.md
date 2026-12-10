# Proposed CLI and portable profiles
GUI and CLI share the same Rust core and capability checks. `backup create|restore`, `export` and `import` (JSON only) are implemented in v0.4; the rest below is planned.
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

## Implemented in v0.4: snapshots and restore (core + CLI)
```bash
opendefaults backup create --output snap.json   # or: export; refuses to overwrite FILE
opendefaults backup restore snap.json --dry-run # or: import; read-only plan, no changes
opendefaults backup restore snap.json --yes     # plan, apply each key independently, report
```
- Format: JSON `version: 1` (`Profile` in core): `name`, `platform`, `os_version`, `created_at`, `entries[]` of `key` + `application {portable_alias, native_id, name}`. Unknown fields, other versions and duplicate keys are rejected. Home paths are redacted like `doctor`, so a redacted native ID restores as missing.
- Restore resolves native ID first, then portable alias, by exact identity against installed apps (never installs). Per key status: `Ready`, `AlreadySet`, `MissingApp`, `Conflict` (ambiguous alias), `Error`; apply adds the normal `ChangeResult` (Windows stays `PendingUser`/guided, never reported as success).
- Drift: `opendefaults check snap.json` (read-only) reports per key `Unchanged`, `Changed{expected,actual}`, `MissingDefault` or `AppUnavailable`; `opendefaults check --broken` lists current defaults whose handler is reported unavailable or is absent from that key's compatible applications (the global app list is incomplete, so it is never used to flag a handler; a separate mode, so `doctor` JSON stays unchanged). Drift checks the current handler first, then per-key candidates, falling back to the app list only if per-key lookup fails. Both support `--json`; exit 0 clean, 5 drift/broken found, usual codes for errors.
- Exit codes: 0 all ok, 3 partial, 1 nothing succeeded. Applying needs `--yes` or an interactive confirmation. YAML/TOML, `profile apply <name>` and desired-profile authoring remain planned.

## History and undo

Applied changes from `set`, restore/import and the desktop app are appended to a JSON Lines history (version 1, newest 1000 kept, home paths redacted, corrupt lines skipped). Recording never fails a change.

```bash
opendefaults history --limit 20 [--json]
opendefaults undo <entry-id> --dry-run
opendefaults undo <entry-id> --yes
```

`undo` builds a normal change plan back to the entry's previous default and uses the same confirmation rules as `set`; it fails clearly when the previous app is not installed. `--history-file FILE` overrides the default location (`~/Library/Application Support/OpenDefaults`, `$XDG_DATA_HOME/OpenDefaults` or `%APPDATA%\OpenDefaults`).
