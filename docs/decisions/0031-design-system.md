# 0031: One design system (soft glass, pill controls, Manrope)

Status: accepted, by the product owner's instruction. Supersedes the SAP Horizon visual values of ADR 0010 (the Next.js decision itself stands).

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

## Folded in from removed ADR 0013 (web UI architecture)

Components are shadcn/ui on Base UI primitives (accessible focus, keyboard, ARIA), owned in `src/components/ui`; heavier libraries
(TanStack Table, React Hook Form + Zod, Recharts, cmdk, Sonner) are adopted one at a time for a stated reason. UI permissions are
convenience only: `/me` lists permissions and the API checks every action. One helper turns an API call into data or an `ApiFailure`;
reads retry once on server or network errors, never on 4xx, and mutations never retry. Accessibility target is WCAG 2.2 AA (skip link,
visible focus, reduced motion), with an axe check on the main screens in both themes that does not replace keyboard and screen-reader testing.

## Folded in from removed ADR 0049 (role spaces)

A space is a named work area (Buying, Selling, Warehouse, Accounting, Production, Controlling, Reports, Administration) defined in code;
each module nav group declares its `space`, an item may name several. `accessFor` (`apps/web/src/shell/spaces.ts`) shows a space when it
has a usable app and the person holds one of its `works` permissions (write, post, approve); reading alone does not count, and a person
with no work permission (a viewer) gets every readable space. Administration > Roles and Users explain access in the browser. Spaces are
not security: the API still enforces every permission. `apps/web/e2e/spaces.spec.ts` pins the built-in roles.

## Folded in from removed ADR 0060 (signature images)

A person may store one PNG or JPEG of their own signature (at most 200 KB, type read from the first bytes) to print on documents they
prepared or approved. Only the owner sets or removes it (`/me/signature`, audited, image not in the entry). It is never listable by user
id: a purchase order's `signers` endpoints return the image only for its creator or recorded approvers, and need `purchase_order.read`.
It is a picture, not a qualified electronic signature, not bound to the document, and past documents print the current image.

Addendum, signatures on every printed document: requisitions, supplier and customer invoices, quotations, sales orders, journal entries,
goods receipts, stock transfers and stock counts print a "signed by" block like a purchase order. The people come only from the record
and the audit log (creator, approver, poster, receiver, reverser, and for a quotation whoever sent it), never from a name anyone typed.
`GET /documents/{kind}/{id}/signers` lists them (name, roles, what they did, when, whether they have an image) and
`.../signers/{user_id}/signature` returns the image only for one of those people; both need the document's own read permission, and
purchase orders keep their own endpoints because their approvers come from the approval engine. A line nobody has signed prints blank
with its label. Still never listable by user id, and still only a picture.
