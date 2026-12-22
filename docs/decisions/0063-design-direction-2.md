# 0063: Design direction 2 (warm ground, ink, one orange accent)

Status: accepted, by the product owner's instruction (`docs/design/matys-direction.md`). Replaces the colour, radius and shadow VALUES of ADR 0058; its structure (components, layout rules, accessibility rules, Manrope, Magic UI choices) stands.

## Context

The owner asked for the look of https://www.matys.ai/ in the app. The brief estimated values from pictures. On 2026-12-22 the live page's computed styles were read with `agent-browser eval` and the values below are measured, not estimated.

## What was measured on matys.ai

- **Ground.** The page is not cream throughout. The hero is a dark warm black `#0c0a09` with a green-to-orange mesh image; the sections below are near white with soft peach and sage radial washes (section backgrounds `#ffffff`, `#ebe8e5`, `#f0efed`, with a mesh image under a 92% white layer). Dark surfaces: `#191816`, `#1f1e1b`, `#252320`.
- **Ink and greys.** Heading ink `#191816`; body greys `#59564c`, `#7a746c`, `#3d3a35`; light text on dark `#f6f7f5`.
- **Hairlines.** Cards are not bordered; they use an inset or spread hairline of `0.5px` at `rgba(11,10,9,0.08 to 0.12)`.
- **Accent.** Chart orange `#ff7e16`; success `#227746` / `#198138`; danger `#c5221f` / `#ff1b38`.
- **Radii.** Buttons 15.6px, cards 19.2px, large panels 31.2px, small chips 6 to 12px. Buttons are 40px high (48px for the main call to action), 15px, weight 500.
- **Shadows.** `0 4px 48px rgba(0,0,0,.16)`, `0 16px 32px rgba(0,0,0,.28)`, `0 12px 24px rgba(0,0,0,.25)` (floating product cards).
- **Type.** UI text is Inter. Display headings use "seasonMix" (a serif, 64px / weight 400 / tracking -0.64px / line height 1.1 for the h1, 42px / 400 / -0.48px for h2). seasonMix is a commercial or unlicensed-for-us face, so it is NOT used.

## Decision

1. **Tokens** (`apps/web/src/index.css`), light: ground `#f4efe8` with a peach and a sage wash (`#f8e3d2`, `#e2e8dc`); ink `#191816`; muted text `#59564c`; hairline `#e6dfd5`; muted surface `#f0efed`; accent surface `#ebe8e5` (the last two are Matys's own). One accent: chart orange `#e8590c` (3.7:1 on white, enough for graphics; Matys's `#ff7e16` is only 2.6:1 on white, so it is kept for dark mode only) and `--brass` `#c2410c` (white text on it is 5.2:1). Focus ring is ink, not blue. Success `#227746`, destructive `#c5221f`. Charts: `chart-1` orange, `chart-5` warm grey for comparisons.
2. **Dark** keeps parity: ground `#0c0a09`, cards `#1f1e1b`, popovers `#252320`, text `#f6f7f5`, accent `#ff7e16`, ring light.
3. **Radius.** Panel 28 to 24, card 20 to 16 (dense 12 and pill controls unchanged). Matys uses larger radii on marketing panels, but a dense app gains nothing from them.
4. **Shadows.** Soft: `0 0 0 .5px rgba(11,10,9,.08), 0 1px 0 #fff inset, 0 8px 30px rgba(60,40,20,.06)`; float `0 4px 48px rgba(60,40,20,.16)` with the same hairline.
5. **Type.** Manrope stays (OFL, self-hosted). Page titles move to weight 400, 36px, tracking -0.02em; section titles weight 500; key figures weight 500. Matys's serif is not copied. A display face is a separate decision: any new font must be OFL and self-hosted.
6. **Key figure.** `TrendBadge` is now a single chip (arrow, sign, percent) with a caption that defaults to "vs last period"; callers that know their period still pass a note.
7. Buttons stay pills (the brief says black pill); Matys's 15.6px buttons are noted but not adopted.

## Consequences

Every screen picks the look up through tokens; no per-page edits. Status colours of the donut on Home still use four hues (one accent per chart is not yet true for category charts; to be revisited with the dashboards work). Contrast pairs were chosen for AA and are checked by `e2e/a11y.spec.ts`.

## Addendum: Home as a briefing and category charts

- Home gets an "Ask Atlas" composer (dark pill-card). It hands the question to the existing assistant dialog, so the AI-on and `ai.use` rules are unchanged; without them it is visible but disabled and says why.
- Home KPI tiles: Revenue and Net result for the last 30 days with their delta vs the previous 30 days, taken from `/control-tower/money` (only for people holding `audit.read` and `finance.read`); the two most important counts keep their tiles. Without that permission Home shows the four count tiles as before. Counts have no previous-period source, so they carry no delta.
- Donut and StackedBar take `mode="ordered"` (graded shades of the one accent, for aging buckets); unordered categories (statuses) use the chart tokens muted 22% toward the card. Both follow light and dark through tokens (the old fixed twelve-hue ring is gone).

## Addendum: public front page, trend honesty

- The front page has a dark warm stage (CSS mesh: green top-left to orange bottom-right, faint diagonal ribs; no external assets), a light two-line headline, the optional assistant's composer as the hero visual (an illustration, captioned as such), a trust row of facts only (open source Apache-2.0, self-hostable, AI optional and off by default, free so no credit card), a "Dashboards when needed" section with three real screenshots of the demo data (apps/web/public/landing/*.jpg, 1200px JPEG, about 110 KB each) and a repeated call to action. The old sample-data preview (`LandingPreview`, `landing-sample`) is removed. The buttons "Create your organisation" and "Sign in" keep their names (tests rely on them); the repeated calls say "Get started free".
- `trend()` returns no trend when the previous 30 days is missing or zero (no "New" or "No change" invented from a zero base). The -0.5% on Home's two tiles was checked against the journal lines: Acme Exports Inc has two posted entries per window, revenue 65,900 against 66,200, expenses 38,222 against 38,396, net 27,678 against 27,804, so each is -0.45%. Correct, and equal by coincidence of the seed.
- Key figures size with their tile (container query) so a long amount never leaves the tile.
- Update after Ask Atlas (#189): the Home composer opens the Ask Atlas drawer for anyone who may read reports; it is disabled only without that permission, and says when no AI model is on (the drawer then offers ready-made examples).
