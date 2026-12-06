# 0005: Frontend stack

> Amended by [0016](0016-modular-platform.md): the app is a launchpad hosting lazy-loaded modules. The tools below are unchanged; only the structure is.


Status: accepted

## Decision

Keep **React 19 + TypeScript + Vite as a single-page app** (the blueprint already fixes React + TypeScript; this
decides the build tool and rendering model). Keep React Router, TanStack Query, openapi-fetch (client generated from
`contracts/openapi/atlas.json`), Tailwind v4 and shadcn/ui.

## Why not Next.js (or another server-rendering framework)

- Atlas is an authenticated back-office app: no SEO, no public pages, so SSR/SSG buys nothing.
- Rust owns business rules, permissions and data. A Node server tier in front would be a second place for auth and
  data fetching to drift, plus another thing to deploy, patch and scale.
- The contract is OpenAPI. A browser-side generated client is enough; a backend-for-frontend is not needed.
- Vite builds to static files: served by any CDN or the reverse proxy, simple to operate and to self-host (the
  project is open source and meant to be self-hostable).

## What makes it enterprise-grade (the work, in priority order)

1. **Tests**: Vitest + Testing Library for components and hooks; Playwright for the end-to-end workflows
   (login → create PO → approve → receive → stock). Playwright is the release gate for the milestone.
2. **Forms**: react-hook-form + zod once forms need cross-field validation (the PO form is the first). Server
   validation stays the authority; the client only improves the experience.
3. **Data grids**: TanStack Table for server-paged, sortable, filterable lists once a list needs more than what
   the current tables do.
4. **Structure**: move from `pages/` to feature folders (`features/procurement`, `features/inventory`) when the
   third domain lands. Shared UI stays in `components/ui`.
5. **Quality gates in CI**: typecheck, ESLint, tests, build, and a check that the generated API types are current.
6. **Accessibility and i18n**: labelled controls (already done), keyboard paths, and an i18n layer before the
   first non-English customer. Money and quantities are always strings from the API; format with `Intl`, never
   compute with JS floats.
7. **Error handling**: a top-level error boundary and a consistent toast/inline error pattern.

## Security note

Tokens currently live in the browser (oidc-client-ts, PKCE, session storage). That is acceptable for the dev
phase and common for SPAs, but it exposes tokens to any XSS. Before a production release, decide between
(a) keeping the SPA with a strict CSP and short-lived tokens, or (b) a thin cookie-based BFF in the Rust API
(`HttpOnly` session cookie, tokens never reach JS). This is the one real argument for a server tier, and it
belongs in the Rust API, not a Node framework.

## Revisit when

A public, SEO-relevant site is added (build it separately, e.g. Astro), or offline/mobile use becomes a
requirement (PWA or native client over the same API).
