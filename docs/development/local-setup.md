# Local setup

Prerequisites: Rust (via rustup), Docker (OrbStack/Docker Desktop), Node 22+, `sqlx-cli`
(`cargo install sqlx-cli --no-default-features --features postgres,rustls`), `jq` optional.

```sh
cp .env.example .env                    # dev-only values
docker compose up -d                    # Postgres 17
./scripts/seed-dev.sh                   # dev signing key (.atlas-signing-key.pem, git-ignored), migrations, two tenants + users
set -a; . ./.env; set +a
cargo run -p atlas-api                  # listens on :3000
cargo run -p atlas-worker               # separate terminal: delivers outbox events (low-stock alerts); stops on Ctrl-C/SIGTERM
cd apps/web && npm install && npm run dev   # Next.js on http://localhost:5173, rewrites /api to :3000
```

Already have a `.env` from the days when Atlas used an external identity service? Delete its `OIDC_ISSUER`, `OIDC_AUDIENCE`,
`OIDC_JWKS_URL`, `ATLAS_PROVISION_CLIENT_ID`, `ATLAS_PROVISION_CLIENT_SECRET` and `ATLAS_IDENTITY` lines and add the two
`ATLAS_PUBLIC_URL` / `ATLAS_SIGNING_KEY_FILE` lines from `.env.example` (or copy that file over it). Then stop the old extra
container (`docker compose up -d --remove-orphans`), and run `./scripts/seed-dev.sh` again: it gives alice, bob and carol native
accounts. A dev database that predates this has the old accounts; the seed converts those three, and `./scripts/reset-dev-db.sh`
starts clean.

## Signing in (ADR 0046, 0051)

Atlas has its own sign-in page and its own accounts; there is nothing else to run. Open http://localhost:5173 and use Sign in with
the emails below. There is no email service: "Forgot password" prepares a link in the `mail_outbox` table, and an administrator
can copy a one-time link from Administration > Users > Actions > Copy reset link. A new organisation's first administrator
comes from `./scripts/create-first-admin.sh "Name" admin@example.com`, which prints such a link (30 minutes, once).
Rotating the signing key: replace the file and restart the API; people stay signed in (refresh tokens do not depend on the key) and the
new `kid` is published at `/.well-known/jwks.json`. `ATLAS_PUBLIC_URL` is the token issuer: do not change it once users exist.

## Organisations and addresses (ADR 0047)

Anyone can create an organisation in the browser when `ATLAS_SIGNUP=open` (the default is `closed`; the very first
organisation of an empty install is always allowed). Each organisation has an address: with `ATLAS_BASE_DOMAIN=localhost`,
`http://localhost:5173/signup` creates `acme` and `http://acme.localhost:5173` is its own sign-in page (browsers resolve `*.localhost` to
your machine, and `next.config.ts` allows those hosts in dev):

```sh
ATLAS_BASE_DOMAIN=localhost ATLAS_SIGNUP=open cargo run -p atlas-api   # plus the settings from .env
```

Administration > Organisation shows the address, custom domains (DNS TXT proof, or `scripts/verify-domain.sh` without DNS) and the email-domain
join rules. More in `docs/deploy/organisations.md`.

Dev logins (all throwaway values): `alice@acme.test` / `alice-dev` (tenant Acme, role admin), `bob@globex.test` / `bob-dev` (tenant Globex, role viewer), `carol@acme.test` / `carol-dev` (tenant Acme, role admin; exists so someone other than alice can approve alice's purchase orders).

## Checks
```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test   # tests need Postgres up
cd apps/web && npm run build && npm run lint
```

## Changing the API
Edit handlers, then `UPDATE_OPENAPI=1 cargo test -p atlas-api openapi` rewrites `contracts/openapi/atlas.json`
(a normal test fails if it drifts), then `cd apps/web && npm run gen:api` regenerates the TypeScript types.

## Resetting
`./scripts/reset-dev-db.sh` DESTROYS the dev Postgres volume, migrates and re-seeds. Dev only.

## End-to-end tests (Playwright)

With the dev stack up (`docker compose up -d`, the dev seed loaded, the API on :3000 and `npm run dev` on :5173):

```bash
cd apps/web && npm run test:e2e
```

Those runs write into your dev database (new orders, and a custom field per run, which pile up). To keep dev data clean, run
`./scripts/e2e-isolated.sh` from the repo root instead: it builds a throwaway database `atlas_e2e` (migrated and seeded),
points the API on :3000 at it for the run, runs Playwright, and puts the dev API back afterwards (extra arguments go to
Playwright). The first run after editing the web app can show sign-in timeouts while Next compiles each page; run it again.

They drive the installed Google Chrome through the real login page (the script uses a throwaway signing key and the dev users seeded from `database/seeds/dev-native.sql`; `E2E_BASE_URL` is the address the browser uses, which is also the token issuer) (alice creates an order, carol approves and
receives it in two deliveries, stock history is checked). Each run creates new orders, so no reset is needed between
runs. Failures leave a screenshot and trace in `apps/web/test-results/`.

## Webhooks (ADR 0019)

The worker sends signed webhooks to https endpoints and refuses addresses that resolve to private, loopback or link-local networks. To try one against a receiver on your own machine, start the worker with `ATLAS_WEBHOOKS_ALLOW_HTTP=1`, which allows plain http and loopback addresses. Never set it in production.

To run the production-style stack instead of developing (self-host, HTTPS, backups): see [install guide](../operations/install.md) and [free hosting](../deploy/free-hosting.md).
