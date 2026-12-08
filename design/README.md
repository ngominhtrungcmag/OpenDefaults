# OpenDefaults UI Design Kit v1.0
Visual baseline: the supplied OpenDefaults screenshot (neutral sidebar, two metric cards, rounded search/filter controls, two-column file association table and footer). The editable SVGs recreate that layout rather than embedding the original screenshot. All content is illustrative, not a screenshot of a working OS integration.

## Preview
![Overview light](mockups/overview-light.svg)
![Overview dark](mockups/overview-dark.svg)

Open [prototype/index.html](prototype/index.html) locally in a browser after cloning; no install, network or build required. It contains eight navigable screens, theme/platform preview, search, category filters, demo association changes, profiles, backup/restore and history. Changes are in-memory and reset on reload; no OS calls.

## Source of truth
- [Design system](DESIGN-SYSTEM.md)
- [Tokens](DESIGN-TOKENS.json)
- [Component contracts](COMPONENTS.md)
- [Implementation handoff](HANDOFF.md)
- [Manual acceptance checklist](QA.md)
- [Mockups](mockups/): editable SVG, light and dark for every screen.
- [Prototype](prototype/): HTML, CSS, JavaScript. Sample values only.

Production must use actual adapter capabilities and observed data. Do not copy demo values or simulated status as real results. No original screenshot binary is included; the reference is recreated in SVG.
