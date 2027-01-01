# Changelog

All notable changes to Atlas ERP. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow the workspace
version in `Cargo.toml`. Upgrade steps: [docs/operations/upgrades.md](docs/operations/upgrades.md).

## [Unreleased]

### Added

- Organisation deletion (ADR 0046, migrations 0073 and 0075, #25): an administrator deletes their organisation after typing its name; it is a soft delete: sessions end at once, the organisation is unreachable and background work stops, the rows stay and an operator can restore it.
- Two-step verification (ADR 0047, migration 0076, #26): optional TOTP with an authenticator app and 10 one-time recovery codes, set up on the Security page; sign-in asks for the code. Wrong codes use the same limits as passwords.
- ADR 0048 (#23): a proposal for bank statement import and reconciliation. Nothing is built yet.

### Changed

- Turning two-step verification on signs the person out of their other sessions; sign-in, confirm and disable share one failure budget per account (5 in 15 minutes).

### Fixed

- A burst of parallel wrong passwords could all pass the failure limit; the check, the password verdict and the count now run under one per-email guard shared by sign-in, change-password, confirm and disable (ADR 0047). Change-password no longer needs two connections at once, which could stall the pool.
- Small foundation fixes (#24): test-send field error, secrets-key test in the checks, link-check slugs.
- js-yaml raised to a version without the uncontrolled resource consumption advisory (#22).

## [0.1.0] - 2026-12-30

The first tagged release: an early preview, not declared ready for production business operations (see the status table in the README). This is what exists today.

### Added

- Demo mode (ADR 0042, migration 0072): `ATLAS_DEMO=1` makes organisations made through sign-up expire (`ATLAS_DEMO_DAYS`, default 7; the worker drops them whole), adds "Try with demo data" on the sign-in page (`POST /demo/try`: a throw-away `sales_clerk` user in one shared demo organisation, rebuilt nightly by `scripts/demo-reset.sh`), a banner in the app, and caps (`ATLAS_DEMO_MAX_ORGS`, `ATLAS_DEMO_MAX_USERS`, `ATLAS_DEMO_MAX_USERS_PER_ORG`). `atlas-api demo replace|drop|adopt|keep`. In demo mode nobody gets a permanent organisation by sign-up: the operator runs `demo keep` for theirs. Unset, nothing changes.
- E-mailed documents carry a PDF (ADR 0041, migration 0067): the purchase order, quotation, sales order or invoice as a PDF made on the server (no browser) with the letterhead, lines, totals and signed-by block, attached to the e-mail and kept with it as it was when sent; an "Attach PDF" box (on by default) in the Email dialog; the attachment name and size in Sent e-mails; and a warning on the E-mail settings page and the Sent e-mails lists when mail is queued but the worker is not running (`GET /email/status`).
- Company glossary (ADR 0037, migration 0064): a versioned markdown document of your terms and metrics at `/glossary`, editable with `glossary.write` (administrators), readable by everyone who can read reports, with a line diff between versions; Ask Atlas receives the current text as reference data.
- Public site ready for a closed install: `/signup` when sign-up is closed explains why and gives three next steps (sign in, the install command with a Copy button, the install guide); invite-only installs say so; a failed settings request shows a retry instead of stale text. The front page drops its sign-up buttons when sign-up is closed (primary action becomes "Run it yourself"). Admin Modules lists Maintenance and People as "Planned, no code yet". `node scripts/check-public-site.mjs` checks landing links and that every module nav entry routes to a real page.
- Dashboards (ADR 0036, migration 0063): a named grid of saved-report tiles at `/dashboards`, created from an Ask Atlas answer ("Add to dashboard") or from saved reports, shared with a role, set as your Home dashboard, with per-tile refresh and loading, empty and error states. Tiles run as whoever opens them.
- Ask Atlas (ADR 0035): a chat screen (`/ask`) and a side drawer on every page where the read-only assistant answers from your own reports (`list_datasets`, `run_report` tools), shows its steps ("Reasoning, N steps") and a chart or table, with data-source chips and Pin to Home. Without an AI model it offers rule-based example questions. Questions and tool arguments are audited. `ATLAS_AI_FAKE=1` selects a deterministic test provider (tests and development only).
- Month-end revaluation (ADR 0033, migration 0062): Finance > Revaluation previews open foreign-currency receivables and payables at the rate of a day (`GET /fx/revaluation-preview`) and `POST /fx/revaluation` posts one entry and its reversal the next day, once per day.
- Realised exchange gain or loss (ADR 0033, migration 0061): foreign-currency invoices can be paid and collected; posting books the difference between the invoice's rate and the rate on the payment date to two new accounts in Finance settings, a live preview on the payment and receipt forms (`GET /fx/settlement-preview`).
- Multi-currency foundation (ADR 0030, migration 0059): ISO 4217 currency list with a searchable `CurrencySelect`, a base currency per company, append-only exchange rates (daily ECB reference rates, opt-in fetch by the worker or Fetch now, or manual entry), a documented triangulation rule, `GET /currencies/convert`, an `exchange_rate` on purchase orders, quotations, sales orders and invoices, foreign-currency invoices posted to the ledger in the base currency, base equivalents in lists and detail pages, Administration > Currencies, permissions `currency.read` and `currency.write`. Rates are daily reference rates, not real-time. Not built: realised and unrealised exchange differences, revaluation, paying or collecting foreign-currency invoices, foreign-currency reports.
- Multi-tenant ERP core on Rust (Axum, SQLx, Postgres with row-level security) and a React web app: master data, inventory with
  ledgered stock movements, procurement (requisitions, purchase orders, receipts), sales (quotations, orders, deliveries),
  finance (chart of accounts, journals, periods, accounts payable and receivable), controlling (cost centres, budgets),
  manufacturing (BOMs, production orders), tax engine, stock valuation and posting.
- Platform: audit trail, approval workflows, notifications and search, saved reports, print layouts and branding, CSV import and
  export, signed webhooks with a transactional outbox and worker, optional read-only AI assistant.
- Atlas's own sign-in, organisations with their own addresses, setup wizard and invitations, role-based spaces.
- Partner network foundation (two-way purchase orders between organisations).
- Fiscal years and gapless legal numbering: fiscal years per company, `CI-2026-000001`-style numbers taken at posting per company and fiscal year, posting needs an open year, `atlas-api audit numbering`, Administration > Companies and Ledger integrity (ADR 0029, migration 0057). Drafts now show `DRAFT-...` until posted. No compliance claim; no expert review.
- Tamper-evident ledger: SHA-256 hash chains over posted journal entries and the audit log, `atlas-api audit verify-chain | head --sign | backfill`, Administration > Ledger integrity (ADR 0028). No compliance claim.
- Operations: `/livez`, `/readyz`, Prometheus metrics, request limits, idempotency keys, graceful shutdown; self-host kit with
  Caddy HTTPS, backup and restore scripts.
- Upgrades (ADR 0027): `GET /version`, `atlas-api migrate` and `atlas-api version`, `ATLAS_AUTO_MIGRATE`, refusal to start on a
  downgraded or edited migration history, `scripts/upgrade.sh` with verified backup and rollback, `scripts/check-migrations.sh`,
  `scripts/test-upgrade.sh`.

### Upgrade notes

- Migrations are forward-only. The migration baseline is 0054: migrations after it follow the expand/contract rules.
- Migration 0059 (multi-currency): each company's base currency starts as its most common journal currency (INR when it has none). Documents that were already past draft before the upgrade keep exchange rate 1, and a rate cannot change once a document leaves draft. Later receipts on such a foreign-currency order value stock at 1, and its invoices default to 1, are refused at posting until the draft invoice has its rate set (Set exchange rate), and the gap between the goods-received clearing at 1 and the payable at the real rate lands in the expense line. Creating a document in a foreign currency with no stored or entered rate now fails with a clear message instead of silently using 1.
