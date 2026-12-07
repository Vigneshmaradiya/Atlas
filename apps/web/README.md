# Atlas web

Next.js (App Router) with React 19, TypeScript, Tailwind v4 and Base UI shadcn components. See ADR 0018.

- `npm run dev` serves http://localhost:5173 and proxies `/api` to the Rust API (`ATLAS_API_URL`, default http://localhost:3000).
- `npm run build` and `npm run start` build and serve the production server on :5173.
- `npm run lint`, `npm run gen:api` (OpenAPI types), `npm run test:e2e` (Playwright against the dev stack).
- Sign-in settings: `NEXT_PUBLIC_OIDC_AUTHORITY`, `NEXT_PUBLIC_OIDC_CLIENT_ID` (defaults suit the local Keycloak).
