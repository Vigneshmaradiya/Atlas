# Atlas

**An open-source ERP you can run yourself: purchasing, stock, sales, finance, controlling and manufacturing on one auditable record, built to cover the same ground as the large ERP suites over time.**

> **Status: early.** Several modules work end to end; others are a first slice (marked *foundation* below). Atlas is not yet
> declared ready for production business operations: no accountant, tax or legal expert has reviewed the finance, sales,
> controlling or manufacturing rules, and Atlas makes no compliance or certification claim for any country. Planned items are plans.

## Who it is for

Any organisation that wants to own its operations software, from a small workshop to a larger group: one install serves many
separate organisations (tenants), each with its own companies, warehouses and users. The first segment being studied is small and
medium manufacturing and distribution businesses; that is a hypothesis to test, not a limit. With native sign-in an organisation can
create itself in the browser (`ATLAS_SIGNUP`), gets its own address (`acme.<your domain>`, or a custom domain it proves with DNS) and
can let colleagues ask to join by email domain: see [ADR 0022](docs/decisions/0022-organisations-and-domains.md) and
[docs/deploy/organisations.md](docs/deploy/organisations.md).

## What works today

| Area | What is merged on `main` | Status |
| --- | --- | --- |
| Procure | Requisitions, purchase orders with approvals (author cannot approve own order), partial goods receipts, reversal, suppliers | Working |
| Stock | Append-only movement ledger, warehouses, transfers, counts, reservations, reorder levels and low-stock alerts, stock reports | Working |
| Sell | Customers, quotations, sales orders (credit-limit check on confirm), deliveries that move stock, documents by e-mail. Billing is under Finance | Working |
| Finance | Chart of accounts, periods, journals with reversal, statements (trial balance, profit and loss, balance sheet, cash flow), supplier invoices with three-way match and payments, customer invoices, receipts and credit notes, aging, tax codes and summary, several currencies with revaluation, stock valuation and posting, a hash chain over posted entries. No bank reconciliation. No accountant has reviewed it | Foundation |
| Controlling | Cost centres, a journal dimension, annual budgets, variance and cost-centre reports | Foundation |
| Manufacturing | Bills of materials, production orders, backflush completion and reversal, component shortages. No routings or order costing | Foundation |
| Reports and dashboards | Report builder, saved and shared reports, pinned tiles, dashboards, control tower, company glossary | Working |
| Ask Atlas | Optional, off by default, read-only over the caller's own permissions, shows its lookups, per-user limits; no write tools. Tested with a built-in test model only | Foundation |
| Data import | Guided CSV import (suppliers, products, customers, unit conversions, accounts, cost centres, opening stock, BOMs, opening balances) with dry run and error report; CSV export | Working |
| Platform | Roles and permissions, audit log, custom fields, signed webhooks, saved views, approval workflows, branding and printed documents with signature lines, e-mail through your own SMTP, setup wizard with four starter packs, module switches | Working |
| Banking, country packs and e-invoicing, document-state designer, manufacturing costing, HR and payroll, maintenance, more industry packs, mobile, translations | See [roadmap](docs/strategy/roadmap.md) | Planned |

*Working* means built and covered by automated tests. *Foundation* means a first slice whose domain rules are neutral defaults,
documented in an ADR and still awaiting a named reviewer. The public site's Product and Roadmap pages say the same; user guide: [docs/user-guide](docs/user-guide/README.md). Detailed gaps: [ERPNext gap analysis](docs/strategy/erpnext-gap-analysis.md).

## The document chain

```
Procure to pay   Requisition -> Purchase order -> Goods receipt -> Supplier invoice (three-way match) -> Payment -> Ledger
Quote to cash    Quotation   -> Sales order    -> Delivery      -> Customer invoice -> Receipt -> Ledger
Make             Bill of materials -> Production order -> Release (reserve) -> Complete (backflush)
```

Each step is a record that cannot be edited afterwards; mistakes are reversed, never erased.

## Ecosystem documents

Read in this order: [PROJECT_BLUEPRINT.md](PROJECT_BLUEPRINT.md) (vision and working agreement) -> [plan.md](plan.md) (execution plan)
-> [docs/decisions/](docs/decisions/) (one ADR per material decision) -> [docs/strategy/roadmap.md](docs/strategy/roadmap.md) and
[erpnext-gap-analysis.md](docs/strategy/erpnext-gap-analysis.md) (what is missing, and what Atlas will not claim) ->
[docs/operations/install.md](docs/operations/install.md) -> [docs/development/local-setup.md](docs/development/local-setup.md).

## Install in about ten minutes

Needs Docker Engine 24+ with the Compose plugin, `git` and `openssl`, and 1 GB RAM free to run. The images are not published for
download yet, so the script builds them from your checkout on its own: the first build compiles the Rust API, takes much longer
than the ten minutes and needs more memory than running it does (a Rust build is memory-hungry; the amount was not measured, so build on a machine with several GB free or expect it to fail on a 1 GB server).

```sh
git clone https://github.com/Vigneshmaradiya/atlas.git && cd atlas
./scripts/install.sh --admin "Acme Ltd" you@example.com   # secrets, build or pull, start, first administrator
# public host with automatic HTTPS: add --domain atlas.example.com (DNS for it first)
```

Open http://localhost:8081 and the link the script prints, and choose a password. Safe to re-run. Backups:
`scripts/backup.sh` and `scripts/restore.sh`. See the [install guide](docs/operations/install.md), the
[free public hosting guide](docs/deploy/free-hosting.md) and [ADR 0023](docs/decisions/0023-deployment.md).

## Local development

Needs Rust, Docker, Node 22+ and `sqlx-cli`. Full steps: [local setup](docs/development/local-setup.md).

```sh
cp .env.example .env && docker compose up -d           # Postgres 17
set -a; . ./.env; set +a
cargo run -p atlas-api                                 # applies migrations, :3000
cargo run -p atlas-worker                              # outbox and webhook delivery
./scripts/seed-dev.sh                                  # two tenants and dev users (see local setup)
cd apps/web && npm install && npm run dev              # http://localhost:5173
```

Checks: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`, then in `apps/web` `npm run build && npm run lint`.

## Architecture in eight lines

1. A modular monolith: one Rust (Axum, SQLx) API with module boundaries; no microservices until one is justified.
2. Rust owns business rules, permissions and transactional writes; the web app only presents them.
3. PostgreSQL is the system of record; money and quantities are `NUMERIC`, never floats.
4. Every tenant table has row-level security and composite `(tenant_id, id)` keys; requests run in a tenant-scoped transaction.
5. Ledgers (stock, journals) are append-only and corrected by reversal.
6. Each state change writes an audit entry in the same transaction.
7. Atlas signs people in itself (ADR 0021, 0051) and verifies its own tokens. The web app is Next.js, typed from the committed OpenAPI contract.
8. A worker delivers outbox events (low-stock alerts, signed webhooks) so side effects never block a transaction.

## AI is optional and read-only

Every workflow works with AI switched off, and it is off by default. When an administrator enables it, "Ask Atlas" can call only
read tools, with the asking user's own permissions, within per-user and monthly limits. AI never writes: create, approve, post
and pay operations are not offered to it, and its output is treated as untrusted. Design and what is built:
[ADR 0014](docs/decisions/0014-ai-integration.md). Atlas makes no claim that its answers are accurate beyond what the tests show.

## Security model in short

- Tenant isolation is enforced by the database (row-level security), not only by application code.
- Every endpoint checks permissions on the server; the interface hiding a button is a convenience.
- Separation of duties: for example, the author of a purchase order cannot approve it.
- Posted records are immutable; corrections are reversals with an audit trail.
- Webhooks are signed and refuse private network addresses by default.
- Install defaults bind to localhost, generate every secret, and ship a hardening checklist.

Report vulnerabilities as described in [SECURITY.md](SECURITY.md).

## Roadmap

What is planned, in what order, and what Atlas will not claim: [docs/strategy/roadmap.md](docs/strategy/roadmap.md). Planned, not
built: workflow designer, localisation packs (per country, each needing a qualified reviewer), tax engine and banking, HR and
payroll, maintenance, industry packs, mobile.

## Contributing

Changes reach `main` through a pull request from a short-lived branch (`feat/...`, `fix/...`); the PR title is a Conventional Commit and
commits are signed off (`git commit -s`, Developer Certificate of Origin). Open an issue before large changes, keep pull requests
focused, add tests for behaviour, and record material decisions as ADRs. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[Apache License 2.0](LICENSE). Why this licence: [ADR 0007](docs/decisions/0007-license-apache-2.md).

---

Atlas is built in the open, one reliable business workflow at a time.
