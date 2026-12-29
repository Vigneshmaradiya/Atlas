# Web app on Cloudflare Pages (optional static export)

> **Not the public website.** This page deploys the Atlas *application* (sign-in, the ERP screens) as static files in front of your API. The small
> marketing and documentation site in `site/` (landing page for search engines, no API behind it) is a separate thing and needs no build:
> on Cloudflare Pages set the root directory to `site` with no build command, or use GitHub Pages ([github-profile.md](../community/github-profile.md), [ADR 0044](../decisions/0044-static-public-site.md)).

`apps/web` can be built as plain static files and served by Cloudflare Pages, with a small Pages Function forwarding `/api/*` to your
Atlas API. The normal Next server build used by `deploy/` (Docker) is **unchanged**; the export is opt-in
(`ATLAS_STATIC_EXPORT=1`, set by `npm run build:pages`).

This is only the **web tier**. Pages cannot host Postgres, the Rust API or the worker: you still need them somewhere with a public
**https** address (the VM in [free-hosting.md](free-hosting.md), for example). Do not use this unless you want the static files on
Cloudflare's network; the Docker route is simpler and has fewer moving parts.

## How it works

| Piece | File | Replaces (server build) |
|---|---|---|
| One page for every URL (the app is one client-side react-router app) | `src/app/[[...slug]]/page.tsx` (`generateStaticParams`), `_redirects` | the optional catch-all rendering on demand |
| `/api/*` forwarding | `apps/web/functions/api/[[path]].ts` | `rewrites()` in `next.config.ts` |
| Security headers (same values, CSP still Report-Only, ADR 0024) | `apps/web/cloudflare/_headers` | `headers()` in `next.config.ts` |

`next.config.ts` drops `headers()`/`rewrites()` in export mode (Next refuses them with `output: 'export'`). The function lives in
`apps/web/functions/` (not under `cloudflare/`) because Pages only looks for `functions/` at the project root, and a root `pages/`
folder would be mistaken for the Next Pages Router.

## Steps

1. **API first.** Run the Atlas API and database somewhere reachable at `https://api.example.com`. Set `ATLAS_PUBLIC_URL` (the
   token issuer) to the **final public address of the web app**, e.g. `https://atlas.example.com`, **before the first administrator
   is created**. It is the issuer and the owner of every account (ADR 0021); changing it later locks everyone out. It must be the
   Pages custom domain, not `*.pages.dev`, unless you accept staying on `*.pages.dev` forever.
2. **Pages project.** Dashboard > Workers & Pages > Create > Pages > connect the Git repository.
   - Root directory: `apps/web`
   - Build command: `npm ci && npm run build:pages`
   - Build output directory: `out`
   - Environment variables (production and preview): `NODE_VERSION=22`, `API_ORIGIN=https://api.example.com` (no path, no trailing
     slash needed; **https only**).
3. **Custom domain.** Pages project > Custom domains > add `atlas.example.com`. Wait until it is active, then use that address as
   `ATLAS_PUBLIC_URL` (step 1) and restart the API.
4. **First administrator**, as in `docs/operations/install.md` (`scripts/create-first-admin.sh`), only now.
5. **Check:** open the domain, sign in, reload on `/purchase-orders`, open `/signup`. In the browser Network tab `/api/...` answers
   from the same origin.

Direct upload instead of Git: `cd apps/web && npm run build:pages && npx wrangler pages deploy out` (wrangler is a tool, not a
dependency of this repo). Run it from `apps/web` so it finds `functions/`.

## The function (`functions/api/[[path]].ts`)

Forwards method, headers (including `Cookie`), query and body (streamed) to `${API_ORIGIN}/<path after /api>` and returns status,
headers (including `Set-Cookie`) and body streamed. It drops hop-by-hop headers and `Host`, never follows redirects (a 3xx goes
to the browser as is), answers 503 when `API_ORIGIN` is unset or not https, and 400 for a path that would leave the API's origin.
Plain `http://localhost` / `127.0.0.1` is accepted only so `wrangler pages dev` can reach a local API; on Cloudflare's edge that
leads nowhere. It does not add `X-Forwarded-For`; the API does not read it today (no per-client-IP logic outside the proxy).

## Limits (Cloudflare Pages free plan, as listed in free-hosting.md, checked 2026-12-11; re-check)

- 25 MiB per file, 20,000 files per deployment, 500 builds per month. The export is about 3.4 MB in 139 files.
- Pages Functions are billed as Workers requests: **100,000 requests per day on the free plan**. Every `/api/*` call is one request,
  static files are not counted. An ERP screen makes several API calls, so a few dozen active users can approach this.
  Over the limit the function returns errors until the day resets (or you move to the paid plan).
- Request/response bodies are streamed, but a Function has a CPU time limit per request (not tested here); large file uploads
  and long Ask Atlas answers are the cases to try first.

## Verified and not verified

Verified on 2026-12-22 on a laptop (macOS, Next 16, wrangler 4.177 / workerd, Atlas API on :3391 with its own database):

- `npm run build:pages` produces `out/` with `index.html`, `_headers`, `_redirects`, no `404.html`.
- `wrangler pages dev out` served `/`, `/purchase-orders` and `/signup` (all from `index.html`), the headers from `_headers`
  (X-Frame-Options, CSP Report-Only), and the function proxied `/api/*` to the local API.
- In a real browser: sign in as alice at the Pages address, Home loaded, a hard reload on `/purchase-orders` stayed signed in
  (the `atlas_refresh` cookie came back through the proxy), `/signup` loaded its settings from the API, no console errors.
- The default `npm run build` (and `ATLAS_STANDALONE=1`) still work, and `next start` still serves every path with the same headers.

Not verified (needs a real Cloudflare account and a public https API):

- Cloudflare's actual routing: that `_redirects` `/* /index.html 200` does not shadow real files under `/_next/`, and the
  automatic single-page fallback (this is why `build:pages` deletes `404.html`). `wrangler pages dev` follows the same rules but
  is not the edge.
- `Secure` cookies: locally the issuer was `http://localhost:8788`, so the cookie was `HttpOnly; SameSite=Lax; Path=/api/auth`
  **without** `Secure`. With an https `ATLAS_PUBLIC_URL` the API adds `Secure` (ADR 0021); that path was not run. The cookie has no
  `Domain`, so it belongs to the Pages host; `Path=/api/auth` matches because the function keeps `/api` in the browser's URL.
- Organisation sub-domains (`acme.example.com`, ADR 0022): the browser's host is forwarded to the API by the app (query
  parameter), but wildcard domains, custom domains and on-demand certificates are Caddy features in the Docker route. On Pages you
  would need a wildcard route and certificates from Cloudflare; not tried, treat as unsupported.
- The Workers CPU/subrequest limits, large uploads, streaming of long responses, the 100k/day quota.

## Rollback

Pages keeps every deployment: Pages project > Deployments > pick the previous one > Rollback to this deployment. To leave Pages
entirely, point the DNS record back at the Caddy/Docker host (`deploy/`); nothing in the API or database depends on where the web
files are served from as long as the public address (the issuer) stays the same.
