# Component contracts
| Component | Data / behavior |
|---|---|
| AppShell / Sidebar | selected route, workspace groups, theme, keyboard navigation |
| Header / StatusBar | product name, settings shortcut, OS, capability, last refresh |
| MetricCard | observed count, loading/unknown, label; no fake production data |
| SearchField / CategoryTabs | query, category, clear, accessible label/pressed state |
| AssociationTable | extension, type description, current app, compatible candidates, capability and status |
| AppPicker | installed candidates, current value, preview before change; guided Windows action |
| AppCatalog / ProtocolTable | native identity, compatible types, assigned protocols |
| ProfileCard / PlanDialog | desired mapping, current mapping, conflicts, missing apps, confirmation |
| BackupList / RestoreDialog | timestamp, schema, OS, per-item restore plan |
| HistoryTable | before/after, status, timestamp, reason; distinguish simulated vs verified |
| Settings | light/dark/system, opt-in monitoring, OS-specific help |
| Empty / Loading / Error | distinguish empty result, unavailable data, retry and unsupported |
| StatusMessage | pending consent, guided action, verified, failed, unsupported, conflict, unknown |

Prototype uses native HTML controls. Production React components should use semantic primitives and typed Rust response DTOs; preserve OS consent and re-query after changes. No success badge until read-back confirms.
