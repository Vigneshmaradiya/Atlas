# 0058: One design system (soft glass, pill controls, Manrope)

Status: accepted, by the product owner's instruction. Supersedes the SAP Horizon visual values of ADR 0018 (the Next.js decision itself stands).

## Context

The screens used three looks (Horizon values, a dark landing page, ad hoc blocks) and had alignment faults: labels beside or touching
their inputs, a select with no label, mixed control heights, raw address slugs in breadcrumbs, a misaligned table header.

## Decision

1. **One visual system, taken from the "Dynamic 365 Business Management Desktop App" shot by RonDesignLab (Dribbble), as inspiration for
   the language only.** No text, names, photos, logos or exact layouts are copied. The language: a soft blue-grey ground with faint
   lilac and blue glows; large translucent glass panels with a big radius and soft shadows; slim round icon buttons; pill inputs with
   a soft inner shadow; a floating rounded modal; avatar chips; white key-figure cards with a big numeral, lighter decimals and a small
   round trend badge; thin line charts with a dashed grid and a value chip; one near-black pill for the active item and the primary
   button; one bright gradient tile, used sparingly for a hero number.
2. **Components the shot does not show are original extensions** in the same language (filter bar, data grid, tabs, status pills,
   empty states, dialogs, charts). Other ERP/POS designs were looked at only to learn which screens an ERP needs, never for colour,
   style or layout.
3. **Tokens** (`apps/web/src/index.css`): light default, dark with parity. Radius: panel 28, card 20, control pill, dense 12. Control
   height 44px (36px small). Shadows `soft`, `float`, `field`. 4px spacing. One accent (`--ring`), semantic success, warning, info and
   destructive in pairs of strong tone plus soft tint. One type scale.
4. **Font: Manrope, SIL Open Font License 1.1** (variable, with tabular figures via `tnum`), self-hosted as woff2 in
   `apps/web/src/fonts/` with `Manrope-OFL.txt`. It replaces the SAP "72" font files, which were removed.
5. **Layout rules, enforced by types and tests.** The label sits above the control (`Field`, `FilterField`); `FilterField` requires a
   label, so a filter without one cannot be written. Never pass `id` to a control inside a `Field` (it breaks the association).
   Breadcrumbs come from `shell/crumbs.ts` (module manifests and page labels), never from raw segments. Specs:
   `e2e/design-system.spec.ts` (no raw slugs, named controls of equal height on four proof screens, shell at 1440 and 1920, theme
   persists), plus the axe sweep in light and dark.
6. **Accessibility.** AA contrast in both themes; text sits on opaque `--card`, glass is only for large surfaces; a visible 2px focus
   ring; 44px targets; trend direction is always also written; every chart has a table reading; `prefers-reduced-motion` honoured.
7. **Magic UI and one dependency, `motion`.** The owner asked for Magic UI components. The registry source (MIT,
   `apps/www/public/r/<name>.json`) is copied into `apps/web/src/components/magicui/` unchanged except for hard-coded colours, which
   become tokens, and the keyframes it declares, which are in `index.css`. Used: NumberTicker (key-figure numerals), BorderBeam (the one
   gradient hero tile on a page), AnimatedCircularProgressBar (setup progress on Home), AnimatedList (unread items on Home), BlurFade
   (a 200ms entrance when a page opens), ShimmerButton, AnimatedShinyText, DotPattern and ShineBorder (landing only). Not used, with
   the reason: BentoGrid (its card needs `Button asChild` and a hard link, which our Base UI button and router do not offer, and its
   hover-reveal call to action does not suit a dense app), AnimatedThemeToggler (drives a `dark` class; ours is a three-way menu on
   `data-theme`), ScrollProgress (listens to the window, but the page scrolls inside `main`), AvatarCircles (needs photographs;
   Atlas keeps none), Marquee, Globe, Ripple, Confetti and the like (continuous motion has no place on data screens).
   **Magic UI has no select, input, table, dialog, tabs, checkbox or form**, so those stay Base UI primitives styled with our tokens.
   `motion` is the only new dependency (bundle impact not measured yet; it is imported only by these files). Every animation honours `prefers-reduced-motion`: `MotionConfig reducedMotion="user"` at the root, and the
   components that animate values or opacity render their plain form for visitors who ask for less motion. Playwright runs with
   `reducedMotion: 'reduce'`, so tests never wait on an animation. The MIT notice is in `THIRD_PARTY_NOTICES.md`.

## Consequences

`/design` (reachable by address only) shows every component in light and dark. Pages are built as PageHeader + FilterBar + Panel +
DataGrid (see `docs/ui-roadmap.md`).

## What remained

Modules converted to the new components page by page are listed in the pull request checklist; pages not yet converted still render
correctly on the new tokens but may use older inline label layouts.
