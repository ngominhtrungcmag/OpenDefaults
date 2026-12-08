# Design system v1.0
Modern minimalist desktop UI. Match the supplied reference: white/near-black surfaces, monochrome navigation, subtle 1px borders, minimal shadow, rounded search and select controls, two metric cards, aligned table rows and quiet status footer. Do not introduce gradients, glass, oversized marketing panels or unrelated accents.

## Layout
Reference frame 1200 × 940; desktop implementation uses flexible width, 208px sidebar, 24px content padding, 72px header, 48px footer, 64px rows. At narrow widths stack cards and use compact or horizontal navigation. Keep scroll in content, not the entire native window where possible. Support OS scaling.

## Tokens
DESIGN-TOKENS.json is the semantic palette and spacing source. Light/Dark/System theme; neutral surfaces and text, blue focus only, semantic green/amber/red for status with text. System font stack, 12px captions, 14px controls/body, 20px headings, 24px brand, 32px metrics. Spacing 4/8/12/16/20/24/32/40; radius 8 controls, 12 cards, pill search/select, 20 demo frame. No large decorative shadows.

## Icons and accessibility
Lucide-style outline icons (production Lucide); installed app icons from platform APIs, fallback generic icon. Keyboard focus visible, native controls or accessible primitives, labels, semantic headings and tables, reduced motion, no color-only meaning. Verify WCAG AA contrast, zoom, keyboard and screen readers during implementation. No unverified accessibility certification.

## Navigation
Workspace: Overview, File Types, Applications, Protocols. Management: Profiles, Backups, History, Settings. Overview starts with File Associations and two summary cards, like the reference. Search and filter stay near the table; no floating controls that obscure rows.
