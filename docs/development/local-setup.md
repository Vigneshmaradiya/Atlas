# Local setup

Prerequisites: Rust (via rustup), Docker (OrbStack/Docker Desktop), Node 22+, `sqlx-cli`
(`cargo install sqlx-cli --no-default-features --features postgres,rustls`), `jq` optional.

```sh
cp .env.example .env                    # dev-only values
docker compose up -d                    # Postgres 17 + Keycloak (realm `atlas`, imported on first start)
set -a; . ./.env; set +a
cargo run -p atlas-api                  # applies migrations, listens on :3000
cargo run -p atlas-worker               # separate terminal: delivers outbox events (low-stock alerts); stops on Ctrl-C/SIGTERM
./scripts/seed-dev.sh                   # two tenants + users (run once, after the API has migrated)
cd apps/web && npm install && npm run dev   # Next.js on http://localhost:5173, rewrites /api to :3000
```

Dev logins (Keycloak): `alice` / `alice-dev` (tenant Acme, role admin), `bob` / `bob-dev` (tenant Globex, role viewer), `carol` / `carol-dev` (tenant Acme, role admin; exists so someone other than alice can approve alice's purchase orders). An already-running Keycloak only reads the realm file on first start, so add carol through its admin API or run `./scripts/reset-dev-db.sh` and recreate the Keycloak volume.
Keycloak admin console: http://localhost:8080 (`admin` / `admin_dev`). All of these are throwaway dev values.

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
To re-import the Keycloak realm after editing it: `docker compose rm -sfv keycloak && docker compose up -d keycloak`.

## End-to-end tests (Playwright)

With the dev stack up (`docker compose up -d`, the dev seed loaded, the API on :3000 and `npm run dev` on :5173):

```bash
cd apps/web && npm run test:e2e
```

Those runs write into your dev database (new orders, and a custom field per run, which pile up). To keep dev data clean, run
`./scripts/e2e-isolated.sh` from the repo root instead: it builds a throwaway database `atlas_e2e` (migrated and seeded),
points the API on :3000 at it for the run, runs Playwright, and puts the dev API back afterwards (extra arguments go to
Playwright). The first run after editing the web app can show sign-in timeouts while Next compiles each page; run it again.

They drive the installed Google Chrome through the real Keycloak login (alice creates an order, carol approves and
receives it in two deliveries, stock history is checked). Each run creates new orders, so no reset is needed between
runs. Failures leave a screenshot and trace in `apps/web/test-results/`.

## Webhooks (ADR 0019)

The worker sends signed webhooks to https endpoints and refuses addresses that resolve to private, loopback or link-local networks. To try one against a receiver on your own machine, start the worker with `ATLAS_WEBHOOKS_ALLOW_HTTP=1`, which allows plain http and loopback addresses. Never set it in production.

To run the production-style stack instead of developing (self-host, HTTPS, backups): see [install guide](../operations/install.md) and [free hosting](../deploy/free-hosting.md).
