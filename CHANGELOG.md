# Changelog

All notable changes to Atlas ERP. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow the workspace
version in `Cargo.toml`. Upgrade steps: [docs/operations/upgrades.md](docs/operations/upgrades.md).

## [Unreleased]

Atlas has not had a tagged release yet; this is what exists today.

### Added

- Multi-tenant ERP core on Rust (Axum, SQLx, Postgres with row-level security) and a React web app: master data, inventory with
  ledgered stock movements, procurement (requisitions, purchase orders, receipts), sales (quotations, orders, deliveries),
  finance (chart of accounts, journals, periods, accounts payable and receivable), controlling (cost centres, budgets),
  manufacturing (BOMs, production orders), tax engine, stock valuation and posting.
- Platform: audit trail, approval workflows, notifications and search, saved reports, print layouts and branding, CSV import and
  export, signed webhooks with a transactional outbox and worker, optional read-only AI assistant.
- Atlas's own sign-in, organisations with their own addresses, setup wizard and invitations, role-based spaces.
- Partner network foundation (two-way purchase orders between organisations).
- Fiscal years and gapless legal numbering: fiscal years per company, `CI-2026-000001`-style numbers taken at posting per company and fiscal year, posting needs an open year, `atlas-api audit numbering`, Administration > Companies and Ledger integrity (ADR 0056, migration 0057). Drafts now show `DRAFT-...` until posted. No compliance claim; no expert review.
- Tamper-evident ledger: SHA-256 hash chains over posted journal entries and the audit log, `atlas-api audit verify-chain | head --sign | backfill`, Administration > Ledger integrity (ADR 0055). No compliance claim.
- Operations: `/livez`, `/readyz`, Prometheus metrics, request limits, idempotency keys, graceful shutdown; self-host kit with
  Caddy HTTPS, backup and restore scripts.
- Upgrades (ADR 0053): `GET /version`, `atlas-api migrate` and `atlas-api version`, `ATLAS_AUTO_MIGRATE`, refusal to start on a
  downgraded or edited migration history, `scripts/upgrade.sh` with verified backup and rollback, `scripts/check-migrations.sh`,
  `scripts/test-upgrade.sh`.

### Upgrade notes

- Migrations are forward-only. The migration baseline is 0054: migrations after it follow the expand/contract rules.
