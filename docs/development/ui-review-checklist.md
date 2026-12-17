# UI review checklist

Use this for any screen change and for the periodic sweep. Review each screen in **light and dark**, at **1440, 1024 and 390** pixels wide, with the demo data (`./scripts/seed-demo.sh`), and look at the real screenshot rather than the code.

## How to take them

Run a dev server from your own worktree on another port, sign in as `alice@acme.test`, and use `agent-browser` (set the viewport, open the route, screenshot). Set the theme with `localStorage.setItem('atlas-theme', 'light' | 'dark')`. Keep before and after pictures for anything you fix.

## What to look for

1. **Alignment.** Labels sit directly above their controls; controls in one row share a baseline and height; columns of numbers are right-aligned; panel headers have the same height; nothing is touching an edge or a neighbour.
2. **Labels.** Every control has a visible label (use `Field`; a bare `OptionSelect` beside labelled inputs is a bug). Icon-only buttons have an accessible name. Table and grid rows use `aria-label`s that say which row.
3. **Overflow and clipping.** No horizontal page scroll at 390. Nothing cut off at a panel edge: tables, chips, buttons, chart axes and legends. Long names wrap or truncate with an ellipsis; select values stay readable (they wrap below 640px). The top bar fits at 390.
4. **Units and number format.** Quantities are grouped (en-IN), at most 4 decimals, trailing zeros trimmed, with the unit next to them. Money has the currency's own decimals. Dates use the shared formatters. Use `formatQty`, `formatAmount`, `formatMoney`, or the DataGrid kinds `number`, `amount`, `money`; never print a raw API decimal.
5. **Names and titles.** The breadcrumb ends with the record's number or name (RecordHeader reports it); the page has one `h1`; status badges use the shared badge.
6. **States.** Check the empty state (what to do next), the loading skeleton (no layout jump), the error state (message and retry), a long list (paging) and a disabled action (why).
7. **Mobile lists.** Lists a person uses on a phone pass `cards` to `DataGrid` so rows become cards below 640px; bulk-selection checkboxes still work in card view.
8. **Focus and keyboard.** Tab through the page: every control shows a visible focus ring, the order follows the visual order, dialogs trap focus and return it on close.
9. **Contrast.** Text and icons stay readable on both themes, including muted text on cards, placeholders, disabled controls, badges and chart colours (WCAG AA, 4.5:1 for body text).
10. **Console.** Open the browser console: no errors or warnings from the page (a Next dev "Issue" badge means there is one).
11. **Sticky and layered elements.** Sticky bars (form actions, record tabs) have a solid surface and do not cover content that the person still needs to reach.

## Before opening the PR

`npx tsc --noEmit`, `npm run lint`, and the e2e suite (`scripts/e2e-isolated.sh`) all pass, and the PR description names which screens were reviewed and in which themes and widths.
