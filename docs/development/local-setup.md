# Local development setup (Rust API, Postgres, Next.js web app)

How to run every part of Atlas on your own computer for development. If you only want to see Atlas running, `./scripts/quickstart.sh` is faster
([Deploy Atlas for free](../deploy/deploy-for-free.md)); `./scripts/doctor.sh` tells you which of the tools below are missing.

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

## Signing in (ADR 0021, 0051)

Atlas has its own sign-in page and its own accounts; there is nothing else to run. Open http://localhost:5173 and use Sign in with
the emails below. There is no email service: "Forgot password" prepares a link in the `mail_outbox` table, and an administrator
can copy a one-time link from Administration > Users > Actions > Copy reset link. A new organisation's first administrator
comes from `./scripts/create-first-admin.sh "Name" admin@example.com`, which prints such a link (30 minutes, once).
Rotating the signing key: replace the file and restart the API; people stay signed in (refresh tokens do not depend on the key) and the
new `kid` is published at `/.well-known/jwks.json`. `ATLAS_PUBLIC_URL` is the token issuer: do not change it once users exist.

## Organisations and addresses (ADR 0022)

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

### Keeping `target/` small
A fresh `cargo test --workspace --no-run` is about 4 GB. A long-lived `target/` grows far past that (one reached 53 GB), because Cargo never
deletes artifacts of old dependency versions, other branches or earlier clippy runs. When it passes about 10 GB run `cargo clean`
(a full rebuild takes a few minutes). `CARGO_INCREMENTAL=0` saves a further ~250 MB per crate at the cost of slower rebuilds after a small edit.
Each worktree with its own `target/` multiplies this: remove the worktree's `target/` when you remove the worktree.

## Changing the API
Edit handlers, then `UPDATE_OPENAPI=1 cargo test -p atlas-api openapi` rewrites `contracts/openapi/atlas.json`
(a normal test fails if it drifts), then `cd apps/web && npm run gen:api` regenerates the TypeScript types.

## Demo data

`./scripts/seed-demo.sh` fills a running dev stack (API on :3000, tenant Acme) with believable data on every screen. It is a Node
script (`tools/seed-demo/`, plain `fetch`, no dependency: the work is many dependent calls and several logins, which is clumsy in
shell) that calls the real endpoints as different people, so numbers, audit rows and the hash chains come from Atlas itself.

- **Only adds.** Nothing existing is changed or deleted. A second run prints that the demo is already loaded and does nothing (the
  marker is a disabled webhook endpoint written last). It refuses to run if the ledger already has journal entries but no marker.
  If it stops on a 409/422 it prints the request and the reason; fix the cause and resume with `--only <phase>` (phases are listed in
  `tools/seed-demo/phases.mjs`), then `--finish` (closes the oldest three periods, self-check, marker). Resumed documents are added
  again, so for a clean demo use `./scripts/reset-dev-db.sh` first.
- **Where to look:** tenant Acme, company "Acme Manufacturing Pvt Ltd" (sign in as carol or alice). The seeded records live next to the
  load-test data of that company (about 3,000 purchase orders, so Home's purchase-order tiles are mostly load-test numbers): tell them
  apart by number (seeded orders are PO-000001 up to about PO-000060), codes (suppliers `SUP-*`, customers `C-*`), the warehouses
  PUNE and BLR, and the eight people below. A tenant with only demo data needs `./scripts/create-first-admin.sh` and a seeder login
  per tenant, which this script does not do.
- **Creates** (Acme Manufacturing Pvt Ltd plus a small USD company, Acme Overseas Exports Inc, named to sort after the main one because
  finance pages open on the first company by name and a company cannot be renamed): fiscal years 2025-26 and 2026-27 with monthly
  periods, chart of accounts, posting rules, GST example tax codes, cost centres, budgets, daily-ish rates for USD and EUR; 8 people
  (buyer, approver, two accountants, storekeeper, sales, production planner, viewer; password `Demo-Atlas-2026`, for example
  `priya.nair@acme.test`); 44 products, 13 suppliers, 15 customers, 3 warehouses, opening stock with dated history; requisitions in every
  status, about 45 purchase orders in every status (approval, a two-step workflow, partial receipts and back-orders), supplier invoices
  and payments; quotations, sales orders, deliveries, customer invoices, receipts and a credit note; transfers, stock counts and
  reservations; BOMs and production orders including a shortage; about 100 journal entries (with reversals and a USD one) giving a
  year of revenue and expense; saved views and reports, branding, disabled webhooks, a custom role.
- **Limits of the original seeder:** it predates ADR 0038 (document dates) and ADR 0033 (foreign-currency settlement), so goods
  receipts and deliveries are dated the day you run it and USD and EUR invoices stay open, and Incoming orders stay empty (the Globex
  dev user, bob, is a viewer and cannot accept the invitation). The history mode below has none of these limits. The ledgers are
  append-only and hash-chained, so the seeder never rewrites history with SQL.
- `ATLAS_API` overrides the address; `SEED_PACE_MS` the pause between calls (default 25 ms, far below the 6000 requests per minute limit).

### Twelve months of believable history (`--history`, `--fresh-tenant`)

```sh
# the API must allow sign-up once (it makes the demo organisation and the partner organisation); restart it with:
ATLAS_SIGNUP=open cargo run -p atlas-api
./scripts/seed-demo.sh --fresh-tenant [--slug demo-1] [--name "Larkspur Industrial"]   # a brand-new organisation, nothing else touched
./scripts/seed-demo.sh --history                                                      # into the current organisation (Acme), only if its ledger is still empty
```

Everything is made through the API with its own document date, oldest first, ending today: about 280 purchase orders and 300 sales
orders with receipts, deliveries, invoices and payments, 31 suppliers and 41 customers with invented names (`.example` addresses),
monthly journals, budgets and cost centres, 44 products with a few below their reorder level, requisitions and quotations in every
status, foreign-currency (USD, EUR) invoices both settled (with exchange differences) and open, one month-end revaluation, purchase
orders waiting for approval by alice and carol, and a second organisation ("Globex Distribution Pvt Ltd") connected as a customer whose
orders fill Incoming orders (confirmed, shipped, invoiced, rejected, and some still waiting). Sales and purchasing follow the seasons:
**Q4 means calendar October to December**, which carries the peak (weights in `history-data.mjs`), with a smaller push in March. Open
invoices are spread over not yet due, 1-30, 31-60 and 61+ days overdue (the aging reports have no finer bucket). It runs in about
5 minutes and ends with a self-check (numbering, hash chains, trial balance, no one-day spike in the stock movement chart, aging spread).

- `--fresh-tenant` signs up an organisation (`alice@<slug>.test` and `carol@<slug>.test` are its two administrators and stand in for the
  dev alice and carol; the other people are `priya.nair@<slug>.test` and so on; every password is `Demo-Atlas-2026`). E-mail addresses are unique
  across organisations, so the Acme addresses cannot be reused. Run it again with the same slug and it stops at "address taken";
  use a new slug for another copy. Sign in at the normal address with the e-mail (or `http://<slug>.localhost:5173` when
  `ATLAS_BASE_DOMAIN=localhost`). A run that stops half-way leaves a partial organisation: do not resume it, make another with a new slug.
- `--history` on Acme refuses when the ledger already has journal entries (it does after the original seeder, or after `seed-dev`
  plus load test data in the same company) and when its marker (a disabled webhook) exists.
- **There is no `--reset-demo`.** The demo books journal entries and ledgers are append-only with hash chains, so deleting the seeder's
  records is impossible by design. Seed a new organisation instead; to get rid of an old one, drop the database (dev only).
- Use it on your dev database without losing anything: `--fresh-tenant` only adds a new organisation (and its partner). Your Acme data,
  and the 3,000 load-test orders in it, are untouched; sign in with the new e-mail to see the history. The seeder's dates run
  oldest first, so do not run two seeders at once. `SEED_HISTORY_DAYS=60` makes a short trial.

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

## Webhooks (ADR 0011)

The worker sends signed webhooks to https endpoints and refuses addresses that resolve to private, loopback or link-local networks. To try one against a receiver on your own machine, start the worker with `ATLAS_WEBHOOKS_ALLOW_HTTP=1`, which allows plain http and loopback addresses. Never set it in production.

To run the production-style stack instead of developing (self-host, HTTPS, backups): see [install guide](../operations/install.md) and [free hosting](../deploy/free-hosting.md).
