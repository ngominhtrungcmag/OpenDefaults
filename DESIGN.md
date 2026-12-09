# OpenDefaults desktop design

## U1 product brief

OpenDefaults is an offline desktop app for finding and managing file associations, default applications, and URL protocol handlers. It shows the defaults and capabilities reported by the operating system and previews association changes before confirmation.

## Option A

The table-first layout keeps search and filters together in a sticky toolbar above the results. The **Clean** face uses flat surfaces, thin borders, and Lucide outline icons. The **Neutral** tone uses monochrome controls and reserves green, amber, and red for labeled statuses.

The desktop shell uses a 224px sidebar, 56px brand row and header, and 44px status bar. At widths below 1024px, navigation opens in a modal drawer. Below 640px, metric cards and table rows stack.

## Semantic palette

| Token | Light | Dark |
| --- | --- | --- |
| `--background` | `#fafafa` | `#0b0c10` |
| `--surface` | `#ffffff` | `#14161f` |
| `--surface-overlay` | `#ffffff` | `#1c1f2b` |
| `--text` | `#171717` | `#f4f4f5` |
| `--muted` | `#595959` | `#a1a1aa` |
| `--border` | `#f0f0f2` | `rgb(255 255 255 / 0.1)` |
| `--border-strong` | `#e4e4e7` | `rgb(255 255 255 / 0.16)` |
| `--hover` | `#ededf0` | `rgb(255 255 255 / 0.06)` |
| `--selected` | `#e7e7eb` | `rgb(255 255 255 / 0.12)` |
| `--accent` | `#171717` | `#f4f4f5` |
| `--on-accent` | `#ffffff` | `#14161f` |
| `--focus` | `#2563eb` | `#93c5fd` |
| `--success` | `#166534` | `#4ade80` |
| `--success-bg` | `#f0fdf4` | `rgb(34 197 94 / 0.14)` |
| `--success-border` | `#bbf7d0` | `rgb(34 197 94 / 0.3)` |
| `--warning` | `#92400e` | `#fbbf24` |
| `--warning-bg` | `#fffbeb` | `rgb(245 158 11 / 0.14)` |
| `--warning-border` | `#fde68a` | `rgb(245 158 11 / 0.3)` |
| `--error` | `#b91c1c` | `#f87171` |
| `--error-bg` | `#fef2f2` | `rgb(239 68 68 / 0.14)` |
| `--error-border` | `#fecaca` | `rgb(239 68 68 / 0.3)` |
| `--scrollbar-hover` | `rgb(23 23 23 / .32)` | `rgb(255 255 255 / .36)` |
| `--elevation-modal` | `0 12px 36px rgb(0 0 0 / .18)` | `0 12px 36px rgb(0 0 0 / .48)` |

## Typography and spacing

Use the system font stack at 14px for body text and controls, 12px for captions, 16px for brand text, 20px for page headings, and 32px for metric values. Use the 4px spacing scale with 24px desktop and 16px phone insets. Controls are at least 32px tall, with 8px corner radii and pill shapes for search and category filters. Cards use a 12px radius and 16px padding. Keyboard focus uses a 2px blue outline. The scrollbar thumb appears on hover or keyboard focus within a scroll area. Reduced-motion mode disables drawer and loading animations.

## Screens

- **Overview** summarizes observed file types, applications, and protocols and provides quick access to association search.
- **File Types** filters extensions by query and category and shows shared native types alongside current defaults.
- **Applications** lists installed apps, default assignment counts, and supported types.
- **Protocols** lists URL schemes and their current handlers.
- **Settings** groups appearance, platform capabilities, diagnostics, and Default Guard availability.
- **Profiles**, **Backups**, and **History** remain navigable placeholders with their planned versions.
