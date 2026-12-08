# UI/UX design
Modern clean desktop UI, light/dark/system theme, responsive layout, restrained colors, Lucide icons, native app icons when available.
## Layout
Left sidebar: Overview, File Types, Applications, Protocols; management: Profiles, Backups, History, Settings. Main content: title, observed counts, search, category filter (All/Code/Media/Documents/Archives), sortable list, selected item details and actions. Footer: OS, local configuration and last refresh. Counts must come from actual discovery, not mock data in production.
## Screens
Overview: counts, recent verified changes, warnings and quick links.
File Types: extension, description, native type, current default, change action; show shared type impact. Example rows .md Markdown VS Code, .json JSON VS Code, .cs C# Rider, .sql SQL DataGrip, .pdf Preview, .png Preview, .svg Illustrator, .zip Archive Utility (illustrative only).
Applications: installed app name/icon, native identity, types handled and default assignments.
Protocols: HTTP, HTTPS, mailto and custom schemes; display current handler.
Profiles: Developer, Designer, Content Creator, Office, Privacy and Custom; preview resolution and conflicts.
Backups: timestamp, OS, schema version, restore preview.
History: before/after, outcome, timestamp, source and filter.
Default Guard: notification shows prior and new app, review/restore/accept actions; opt-in monitoring.
## Interaction
Do not use a dropdown that implies an unsupported OS write. Show guided action on Windows, consent prompts where applicable, pending state, refresh/verify, per-item results, retry and actionable errors. Provide loading/empty/error states and keyboard focus, accessible labels and non-color status indicators. Confirm bulk plans, allow cancellation between items and report partial completion.

## Visual reference and handoff
Use [Design Kit v1.0](../design/README.md), [tokens](../design/DESIGN-TOKENS.json), [mockups](../design/mockups/README.md) and [prototype](../design/prototype/index.html) as the visual implementation baseline. Prototype is simulated only.
