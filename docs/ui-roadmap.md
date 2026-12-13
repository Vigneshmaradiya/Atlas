# UI roadmap: from first screen to thousands of records

Every screen is judged against `database/seeds/volume.sql` (3,000 purchase orders, 400 suppliers; run `./scripts/seed-volume.sh`
after `seed-dev.sh`), not against two rows. A screen that only works when it is nearly empty is not done.
Visual values come from the design system of ADR 0058 (soft glass, pill controls, Manrope); `/design` shows every component in light and dark.

## The clutter toolkit (rules every list and record follows)

| Problem at volume | Rule | Where it lives |
|---|---|---|
| Too many rows | Server paging, 25 by default; total shown as `x to y of N`; never load all | `DataGrid` (exists) |
| Can't find one thing | One search box plus **filter chips** for status, supplier, date range; active filters shown as removable chips with a "Clear all" | `FilterBar` (new) |
| Don't know what is in the list | **Status tabs with counts** above the table (All 3,000 · Draft 750 · Approved 750 …), one click to narrow | `StatusTabs` (new, needs a counts endpoint) |
| Same questions asked daily | **Saved views** ("My drafts", "Overdue"), per user, in the URL so they can be shared | `ViewMenu` (new, per-user store) |
| Too many columns | Sensible default columns, **Columns** menu (exists), remembered per list; wide tables scroll with a sticky first column and header | `DataGrid` |
| Rows too tall or too loose | **Density toggle** (comfortable 44px, compact 32px), remembered | `DataGrid` |
| Long lists of the same thing | **Group by** status or supplier with collapsible headers and counts | `DataGrid` (later) |
| Numbers hard to compare | Right-aligned tabular figures, money with currency once in the header, never repeated per cell | `DataGrid` (exists) |
| Heavy records | **Object page**: header facts (5 at most), then tabs (Items, Approvals, Receipts, History); each tab pages its own table | `ObjectPage` (new) |
| Actions buried | One primary action top right; row actions in a menu; bulk actions appear only when rows are selected | page frame |
| Empty, loading, error | Skeleton rows while loading (no layout jump), explained empty state with the next step, error with retry | `DataGrid` states |
| Keyboard users and power users | Command palette (exists), `/` focuses search, `j/k` moves rows, `Enter` opens | shell |
| Reading in dark and light | Contrast checked automatically by the a11y sweep | CI |

## Phases

Each phase is one or two pull requests, checked in light and dark at 1440 and 1280 on the volume data.

1. **Foundations (done)**: Horizon tokens, shell bar, side navigation, list-report panel, message strip, `/design` page, Next.js app.
2. **List reports at scale** (status tabs with counts, density toggle, sticky first column and skeleton rows are done on Purchase orders; filter chips and the other lists remain): `FilterBar` with chips, `StatusTabs` with counts (API: counts by status), density toggle, sticky header and first column, skeleton rows, saved views in the URL. Applied to purchase orders, suppliers, products, stock, users.
3. **Object pages (done for purchase orders)**: the order page has the header facts, a sticky anchor bar (Overview, Items, Approvals, Receiving) that collapses to the order number and status, and a sticky Save and Cancel bar on the form. Supplier and product pages are short and keep their plain layout. A History tab waits for an audit-trail endpoint per record.
4. **Forms and dialogs** (unsaved-changes guard done): form dialogs ask before discarding typed changes and the order form warns before the tab closes. A dialog with two or more field errors also shows one strip listing them, each name jumping to its field. Still to do: guarding in-app navigation, which needs a data router.
5. **Home as a workbench** (first step done): an approver's own decisions with the step each is on, recently opened records (kept in the browser per user), actionable figures. Still to do: a sent-back list for creators (needs a filter on the order list), pinned saved views.
6. **Power features** (keyboard done for lists): `/` focuses search, `j` and `k` move a row highlight, Enter opens the row. Export of the current view is built (Suppliers, Products, Purchase orders: every row matching the search and filters, visible columns, up to 5,000, formulas defused). Bulk select is built in the grid, with activate and deactivate on Suppliers and Products (one call per row, each audited, a partial failure is reported). Still to do: group by, bulk actions on other lists, a single transactional bulk endpoint if a list needs all-or-nothing.
7. **Resume the product backlog**: send back with a reason is done (ADR 0017 amendment, migration 0022). Next: custom fields on purchase orders, then signed webhooks. Sales and Finance only after a domain-review ADR.

## Guidance: every page ships with a guide

A screen that only works if you already know the rules is unfinished. Every new page, and every control that is locked,
forced or "the first one is special", explains itself where it appears.

- **Words are data.** Write the page's topic in `apps/web/src/help/<topic>.ts` (a `HelpTopic`: purpose, 3 to 5 "how it works"
  points, numbered set-up steps, one worked example with real-looking values, and `notBuilt` when part of it does not exist).
  Register it in `help/index.ts`; that also adds it to `/help` (user menu, Help), which is searchable. The files import
  nothing, so they can be translated and reused by docs.
- **Show it with `<GuidePanel topic={...} />`** right under the `PageHeader`. It opens the first time and remembers, per
  person and per browser, if it was closed. Keep each view under about 120 words (`e2e/help-topics.spec.ts` checks it).
  Where the page has a form, pass `onUseExample` so the example button fills the form without saving it.
- **Empty lists use `EmptyState`**: say what the thing is for, and offer the first action. Give that action a name that
  differs from the header button ("Add the first supplier" versus "Add supplier"), so tests and screen readers can tell them apart.
- **Explain the locks.** Use `HelpHint` (a small question mark with a short popover) next to a confusing label, and
  `WhyLocked` under a control that cannot change ("Why is this fixed?"). Do not leave a dead control without a reason.
- **Be true.** Read the code or the ADR for each claim. Say plainly when something is not built yet.

## Open questions

- Saved views: per user in the database (needs a migration and an ADR) or local to the browser first? Recommended: database, since views are shared by link.
- Status counts: a dedicated `GET /purchase-orders/counts` endpoint, so the tabs do not need a second full query.

## Design rules: how to build a page (ADR 0058)

1. `PageHeader` (title, one-line description, real breadcrumb, actions: secondary first, the one primary last).
2. `FilterBar` of `FilterField`s (label required) for anything that narrows data. All controls are 44px and top-aligned; Apply and Reset trail on the right.
3. Content in a `Panel` (glass) holding `Card`s, `KpiTile`s, charts or a `DataGrid`.
4. Forms: `FormGrid` of `Field`s, label above, hint or error below, Cancel then the primary at the bottom right.
5. Empty, loading and error states use `EmptyState`, `TableSkeleton` and `ErrorState`; a guide panel explains the page.

Do: give every control a visible label; use `StatusPill` for states; keep one primary button per screen; use tokens (`bg-card`, `rounded-card`, `shadow-soft`).
Don't: pass `id` to a control inside `Field`; hard-code colours, radii or heights; put a label beside or inside a control; show a raw address segment; use colour alone for meaning.
Spacing is a 4px grid: 16 inside cards, 24 between blocks, 32 page title to content.
