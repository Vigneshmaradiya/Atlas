# Atlas: open-source ERP in Rust and PostgreSQL

[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Open in GitHub Codespaces](https://github.com/codespaces/badge.svg)](https://codespaces.new/Vigneshmaradiya/atlas)

[![CI](https://github.com/Vigneshmaradiya/Atlas/actions/workflows/ci.yml/badge.svg)](https://github.com/Vigneshmaradiya/Atlas/actions/workflows/ci.yml)

**Atlas is an open-source ERP foundation, procurement and inventory first: self-hostable, written in Rust on PostgreSQL, with sales and finance on the same auditable record. One install serves many separate organisations, isolated by Postgres row-level security. AI is optional, off by default and read-only.**

![Atlas home screen, light theme: key figures, quick create, work waiting for you](docs/assets/screenshots/dashboard-light.jpg)

- **Why it exists:** own your operations software instead of renting it. Every document is a record that cannot be edited afterwards; mistakes are reversed, never erased.
- **Try it:** live demo: **`<LIVE DEMO URL: placeholder, not deployed yet>`**. Until the owner deploys it, run it yourself in one command: see [Quick start](#quick-start).
- **Status: early.** Several modules work end to end; others are a first slice. Atlas is **not** declared ready for production business operations, and no domain expert (accounting, tax, legal, manufacturing) has reviewed its finance, sales, controlling or manufacturing rules. See [Status](#status-what-is-real-and-what-is-not).

## Contents

[Screenshots](#screenshots) | [Status](#status-what-is-real-and-what-is-not) | [Quick start](#quick-start) | [Features](#features) | [Architecture](#architecture) | [Module map](#module-map) | [Why another ERP? (FAQ)](#why-another-erp-faq) | [Docs](#documentation) | [Contributing](#contributing) | [Security](#security) | [Licence](#licence)

## Screenshots

Real screens from the seeded demo organisation (a fictional manufacturer; the figures are generated demo data).

| | |
| --- | --- |
| ![Purchase orders list with status tabs, search and export](docs/assets/screenshots/purchase-orders.jpg) | ![Stock ledger: every movement of one product with the balance after each one](docs/assets/screenshots/stock-ledger.jpg) |
| Purchase orders, draft to received | Append-only stock movement ledger |
| ![Sales orders list with status tabs, search, export and totals in the base currency](docs/assets/screenshots/sales-orders.jpg) | ![Atlas home screen, dark theme](docs/assets/screenshots/dashboard-dark.jpg) |
| Sales orders, draft to delivered | The same home screen, dark theme |

## Status: what is real and what is not

*Working* means built and covered by automated tests. *Foundation* means a first slice whose domain rules are neutral defaults, documented in an ADR and still awaiting a named reviewer. No domain expert (accounting, tax, legal, manufacturing) has reviewed the finance, sales, controlling or manufacturing rules, whatever the label.

| Area | What is merged on `main` | Status |
| --- | --- | --- |
| Procure | Requisitions, purchase orders with approvals (author cannot approve own order), partial goods receipts, reversal, suppliers | Working |
| Stock | Append-only movement ledger, warehouses, transfers, counts, reservations, reorder levels and low-stock alerts, stock reports | Working |
| Sell | Customers, quotations, sales orders (credit-limit check on confirm), deliveries that move stock, documents by e-mail. Billing is under Finance | Working |
| Finance | Chart of accounts, periods, journals with reversal, statements (trial balance, profit and loss, balance sheet, cash flow), supplier invoices with three-way match and payments, customer invoices, receipts and credit notes, aging, tax codes and summary, several currencies with revaluation, stock valuation and posting, a hash chain over posted entries. No bank reconciliation. Not reviewed by an accountant | Foundation |
| Controlling | Cost centres, a journal dimension, annual budgets, variance and cost-centre reports | Foundation |
| Manufacturing | Bills of materials, production orders, backflush completion and reversal, component shortages. No routings or order costing | Foundation |
| Reports and dashboards | Report builder, saved and shared reports, pinned tiles, dashboards, control tower, company glossary | Working |
| Ask Atlas (AI) | Optional, off by default, read-only over the caller's own permissions, shows its lookups, per-user limits; no write tools. Tested with a built-in test model only | Foundation |
| Data import | Guided CSV import (suppliers, products, customers, unit conversions, accounts, cost centres, opening stock, BOMs, opening balances) with dry run and error report; CSV export | Working |
| Platform | Roles and permissions, two-step sign-in (TOTP authenticator app with recovery codes), deleting an organisation (typed confirmation; soft delete, an operator can restore it), audit log, custom fields, signed webhooks, saved views, approval workflows, branding and printed documents, e-mail through your own SMTP, setup wizard with four starter packs, module switches | Working |
| Banking, country packs and e-invoicing, document-state designer, manufacturing costing, HR and payroll, maintenance, more industry packs, mobile, translations | See the [roadmap](docs/strategy/roadmap.md) | Planned |

What this means in practice:

- It is a young project with a single maintainer so far. There is no published release, and no customer or production deployment is claimed.
- Atlas makes no compliance or certification claim for any country. Country tax rules, statutory reporting and e-invoicing are not built.
- Planned items are plans. The honest gap list against another open-source ERP is in [erpnext-gap-analysis.md](docs/strategy/erpnext-gap-analysis.md).

## Help wanted

Atlas needs people more than stars. Three ways in, smallest first:

- **Pick a starter issue.** Small, well-described tasks (docs, help topics, shell scripts, tests) are labelled [`good first issue`](https://github.com/Vigneshmaradiya/Atlas/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) and [`help wanted`](https://github.com/Vigneshmaradiya/Atlas/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22). [CONTRIBUTING.md](CONTRIBUTING.md) says how.
- **Review a domain.** No accountant, tax adviser or manufacturing practitioner has reviewed the Finance, tax and manufacturing defaults yet. If that is your field, tell us what is wrong or missing in [Discussions](https://github.com/Vigneshmaradiya/Atlas/discussions).
- **Try an install.** Run the [quick start](#quick-start) or a [free deployment](docs/deploy/deploy-for-free.md) on your own machine and report what broke.

## Quick start

Pick one. Details and limits of each: [Deploy for free](docs/deploy/deploy-for-free.md).

**1. GitHub Codespaces (nothing to install).** Click the badge above. The container in `.devcontainer/` installs the toolchain, starts the stack and loads demo data; port 5173 opens in a browser tab. The first build is slow (30 minutes or more on the smallest machine) and counts against your free Codespaces quota: stop and delete the codespace when done. The demo data loads in the background (`tail -f /tmp/atlas-seed.log`); the sign-in works only after the seed finishes: then sign in as `alice@demo-co.test` with `Demo-Atlas-2026`.

**2. Local quickstart (macOS or Linux, Docker needed, about 4 GB free memory).**

```sh
git clone https://github.com/Vigneshmaradiya/atlas.git && cd atlas
./scripts/quickstart.sh            # checks Docker, builds, starts, loads demo data, prints the URL and sign-in
./scripts/quickstart.sh --dry-run  # only check everything and print the plan
```

It listens on `http://localhost:8081` only. The images are not published yet, so the first run builds them from your checkout (several minutes, memory-hungry Rust build). Stop it with `docker compose -f deploy/docker-compose.yml down` (add `-v` to erase the data).

**3. Your own server, or a free public host.** [docs/deploy/deploy-for-free.md](docs/deploy/deploy-for-free.md) ranks the free paths (Oracle Always Free VM, your own machine plus a Cloudflare Tunnel) and links the walkthroughs. For a real install on a server you own:

```sh
./scripts/install.sh --admin "Acme Ltd" you@example.com   # secrets, build, start, first administrator
```

See the [install guide](docs/operations/install.md). Backups: `scripts/backup.sh` and `scripts/restore.sh`.

**4. Develop on it.** Needs Rust, Docker, Node 22+ and `sqlx-cli`; steps in [local setup](docs/development/local-setup.md).

```sh
cp .env.example .env && docker compose up -d     # Postgres 17
set -a; . ./.env; set +a
cargo run -p atlas-api                           # applies migrations, :3000
cargo run -p atlas-worker                        # outbox and webhook delivery
./scripts/seed-dev.sh                            # two tenants and dev users
cd apps/web && npm install && npm run dev        # http://localhost:5173
```

Checks: `./scripts/check.sh`, or by hand `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.

## Features

- **Procure to pay:** requisition, purchase order with approval and separation of duties, goods receipt, supplier invoice with three-way match, payment, ledger.
- **Quote to cash:** quotation, sales order with credit-limit check, delivery that moves stock, customer invoice, receipt, credit note.
- **Make:** bill of materials, production order, reservation, backflush completion.
- **Stock:** append-only movements, several warehouses, transfers, counts, reservations, reorder alerts, valuation.
- **Finance (foundation):** journals with reversal, statements, tax codes, several currencies, a hash chain over posted entries.
- **Controlling (foundation):** cost centres, budgets, variance reports.
- **Reporting:** report builder, dashboards, control tower, global search.
- **Platform:** roles and permissions, audit log, custom fields, signed webhooks, approval workflows, CSV import and export, e-mail through your SMTP server.
- **Multi-organisation:** one install, many organisations; self sign-up, own address per organisation ([ADR 0022](docs/decisions/0022-organisations-and-domains.md)); an optional demo mode with expiring organisations ([ADR 0042](docs/decisions/0042-demo-mode.md)).
- **Optional AI:** "Ask Atlas", read-only, off by default ([ADR 0014](docs/decisions/0014-ai-integration.md)).

Each step is a record that cannot be edited afterwards. User guide: [docs/user-guide](docs/user-guide/README.md).

## Architecture

1. A modular monolith: one Rust (Axum, SQLx) API with module boundaries, plus a worker for outbox events and signed webhooks. No microservices until one is justified.
2. Rust owns business rules, permissions and transactional writes; the Next.js web app only presents them, typed from the committed OpenAPI contract.
3. PostgreSQL is the system of record. Money and quantities are `NUMERIC`, never floats.
4. Multi-tenancy is enforced by the database: every tenant table has row-level security and composite `(tenant_id, id)` keys, and each request runs in a tenant-scoped transaction.
5. Ledgers (stock, journals) are append-only and corrected by reversal; each state change writes an audit entry in the same transaction.
6. Atlas signs people in itself and verifies its own tokens ([ADR 0021](docs/decisions/0021-native-identity.md)).

Vision and working agreement: [PROJECT_BLUEPRINT.md](PROJECT_BLUEPRINT.md). Execution plan: [plan.md](plan.md). One ADR per material decision: [docs/decisions](docs/decisions/).

## Module map

| Path | What lives there |
| --- | --- |
| `apps/api` | The Axum HTTP API |
| `apps/worker` | Outbox, webhook delivery and the demo-expiry sweep |
| `apps/web` | The Next.js web app |
| `crates/domains/*` | Business modules: procurement, sales, inventory, finance, controlling, manufacturing, tax, currency, partners, master-data, organisation, onboarding, data-exchange, administration |
| `crates/platform/*` | Cross-cutting: identity, audit, errors, email, notifications, search, webhooks, workflow, reliability, ai |
| `crates/infrastructure/database` | Tenant-scoped transactions (`begin_tenant`) |
| `database/migrations` | Numbered SQL migrations |
| `deploy`, `scripts` | Install, quickstart, backup, smoke test, release scripts |

## Why another ERP? (FAQ)

**Is there an open-source ERP that is a real alternative to SAP?** Not yet from Atlas, and it does not claim to be one. SAP-class breadth is the long-term direction (see the [roadmap](docs/strategy/roadmap.md)); today Atlas covers purchasing, stock, sales and a finance foundation. Mature open-source ERPs such as ERPNext and Odoo cover far more today. Atlas is for people who want a smaller, stricter core they can read.

**What is different?** A Rust core where the database enforces tenant isolation, ledgers that cannot be edited, an audit entry written in the same transaction as every change, separation of duties built in, and AI that can only read.

**Can I self-host it?** Yes: that is the main way to run it. Docker Compose with automatic HTTPS, generated secrets and backup scripts; see the [install guide](docs/operations/install.md).

**How does multi-tenancy work with Postgres row-level security?** Each request opens a transaction scoped to one tenant; policies on every tenant table make other tenants' rows invisible even if application code has a bug. See [ADR 0001](docs/decisions/0001-tenant-isolation-rls.md).

**Can I use it for my business today?** As a pilot or to evaluate, yes. As your only books of record, not yet: no domain expert has reviewed the finance, sales, controlling or manufacturing rules, and there is no bank reconciliation or country tax pack.

**Does it need AI?** No. Every workflow works with AI off, and it is off by default.

More answers: [docs/user-guide/faq.md](docs/user-guide/faq.md).

## Documentation

[User guide](docs/user-guide/README.md) | [Install](docs/operations/install.md) | [Deploy for free](docs/deploy/deploy-for-free.md) | [Local setup](docs/development/local-setup.md) | [Roadmap](docs/strategy/roadmap.md) | [Decisions (ADRs)](docs/decisions/) | [Changelog](CHANGELOG.md)

## Contributing

Contributions are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md) and the small, scoped tasks in [docs/community/starter-issues.md](docs/community/starter-issues.md). Changes reach `main` through a pull request from a short-lived branch; the PR title is a Conventional Commit and commits are signed off (`git commit -s`, Developer Certificate of Origin). Add tests for behaviour and record material decisions as ADRs.

## Security

Tenant isolation is enforced by the database, every business endpoint checks permissions on the server (the open routes are limited to sign-in and sign-up flows, including session refresh, sign-out, password reset and requests to join an organisation, health and version, the public OpenAPI document and token signing keys, organisation name, logo and domain lookups, the demo entry point, and invitation and partner links, which carry a one-time token), posted records are immutable, webhooks are signed and refuse private network addresses by default. Report vulnerabilities as described in [SECURITY.md](SECURITY.md); do not open a public issue.

## Licence

[Apache License 2.0](LICENSE). Why: [ADR 0007](docs/decisions/0007-license-apache-2.md).
