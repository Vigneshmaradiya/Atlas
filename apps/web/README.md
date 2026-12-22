# Atlas web

Next.js (App Router) with React 19, TypeScript, Tailwind v4 and Base UI shadcn components. See ADR 0010.

- `npm run dev` serves http://localhost:5173 and proxies `/api` to the Rust API (`ATLAS_API_URL`, default http://localhost:3000).
- `npm run build` and `npm run start` build and serve the production server on :5173.
- `npm run lint`, `npm run gen:api` (OpenAPI types), `npm run test:e2e` (Playwright against the dev stack).
- Sign-in is Atlas's own page (ADR 0021, 0051); the browser needs no sign-in settings.
