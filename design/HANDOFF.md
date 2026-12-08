# Implementation handoff
1. Read docs/UI-UX.md and design tokens before building React/Tauri UI.
2. Use AppShell, Sidebar, MetricCard, SearchField, CategoryTabs, AssociationTable, AppPicker, PlanDialog, StatusBar and StatusMessage as reusable components. Do not introduce an unrelated dashboard template.
3. Map semantic tokens to CSS variables and shadcn/ui; use actual Lucide and app icons. Preserve reference layout, light/dark contrast and typography.
4. Replace demo fixtures with typed Tauri commands via shared Rust core; use loading, empty, failure and unsupported states. Counts reflect discovered data.
5. On Windows show guided action and read-back, not silent writes; macOS consent and Linux desktop differences must be surfaced. Batch changes use preview, explicit confirmation and per-item results.
6. Implement settings, profiles, backups, history only as real capabilities become available. Do not advertise prototype functionality as shipped.
7. Compare desktop screenshots at 1200x940 and 1024x768 with SVG baselines; exercise keyboard and light/dark. Update STATUS.md with results.
