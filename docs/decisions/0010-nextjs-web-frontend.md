# 0010: Move the web app from Vite to Next.js (App Router)

Status: accepted. Supersedes the earlier "Vite SPA" decision. The product owner chose Next.js.

## Decision

`apps/web` is a Next.js 16 app using the App Router. This first step changes the framework, not the screens:

- One optional catch-all route, `src/app/[[...slug]]`, renders the existing react-router app in the browser only
  (`dynamic(..., { ssr: false })`). Sign-in, `window` and `localStorage` never run on the server.
  This is the first step of Next's own "Migrating from Vite" guide.
- Screens move to App Router files one at a time in later PRs, each with its own review. Until then every component,
  manifest and test is unchanged.
- **Node server, not static export.** The catch-all is rendered on demand, so a deep link to a record with an id the
  build has never seen (`/purchase-orders/<new uuid>`) works. `output: 'export'` cannot do that, and it cannot proxy `/api`.
  Nothing in `infrastructure/` deploys the web app as static files today.
- **Port 5173 is kept** (`next dev -p 5173`, `next start -p 5173`): the Playwright config and the default `ATLAS_PUBLIC_URL` assume it.
- `/api/*` is rewritten to the Rust API in `next.config.ts` (what the Vite dev proxy did), so the API needs no CORS setup.
- The sign-in settings once passed to the browser are gone (ADR 0025): the web app needs no runtime configuration.
- `src/pages` was renamed `src/screens`: Next treats a `src/pages` folder as its legacy Pages Router.
- Tailwind v4 runs through `@tailwindcss/postcss`; the Hallmark stamp is still the first line of `src/index.css`.
- `strict` stays off in `tsconfig.json`, as it was; turning it on is a separate change.

## Dependencies

Added `next`, `@tailwindcss/postcss`, `postcss`. Removed `vite`, `@vitejs/plugin-react`, `@tailwindcss/vite`.
Reason: the product owner's decision, and the App Router is the route to server rendering, route files and
streaming for the later redesign.

## Licences

Next installs `sharp` as an optional dependency for `next/image`, and sharp's prebuilt `@img/sharp-libvips-*` packages are
LGPL-3.0-or-later, which the licence allow-list in `.github/workflows/licenses.yml` rejects. Atlas does not use `next/image`
(`images.unoptimized: true`), so sharp is never loaded. The check now skips only packages starting with `@img/sharp-libvips`;
the allow-list itself is unchanged. If the web app ever needs image optimisation, revisit this with the licence owner first.

## Consequences

- Next dev adds a route announcer (`role=alert`, empty) to every page; two Playwright locators were made specific.
- The dev badge is switched off (`devIndicators: false`) so it never sits over the app.
- Production runs a Node process (`next start`) next to the API; the deployment docs must say so when they exist.

## Visual system (added with the Horizon tokens)

The look follows SAP Fiori Horizon, read from its open-source sources: `SAP/theming-base-content` (`sap_horizon` and
`sap_horizon_dark`, Apache-2.0) and `SAP/ui5-webcomponents` (Apache-2.0). Values taken: neutrals, text and label greys,
field and list borders, status fills, control and bar sizes, radii, focus ring, page padding, dark palette. Not taken: SAP's
brand blue (`#0070f2`), logos or any component code. The accent is Atlas blue (`#0b63ce`, dark `#4db1ff`); brass is retired.
Layout and behaviour were also studied in Frappe (MIT) and Odoo (LGPL-3.0): sticky table header, skeleton and empty states,
status strip on a record. No code from either was copied. All colour lives in the token block of `src/index.css`, so the
palette can change in one file. `/design` lists each rule with its source token.

## Folded in from removed ADR 0005 (frontend stack)

The stack kept under Next.js: React 19, TypeScript, React Router, TanStack Query, openapi-fetch (client generated from
`contracts/openapi/atlas.json`), Tailwind v4 and shadcn/ui. Atlas is an authenticated back-office app, so server rendering buys no SEO
and a Node tier must not become a second place for auth or data rules: Rust owns them. Money and quantities are always strings from
the API, formatted with `Intl`, never computed with JS floats. Server validation stays the authority; client forms only improve the
experience. A public SEO site, if ever added, is built separately.
