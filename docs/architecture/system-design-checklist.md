# System design checklist

Audited 2026-12-12 against the code on `main` (not against intentions). Status: **have**, **partial**, **missing**.
Each missing or partial row is a work package in `docs/strategy/product-plan.md` workstream N.

## Reliability

| Practice | Status | Evidence / gap |
|---|---|---|
| Health check | have | `/livez`, `/readyz` (database, migrations, outbox reported), `/health` kept (ADR 0050) |
| Graceful shutdown | have | API and worker drain on SIGTERM; the API gives up after `ATLAS_SHUTDOWN_GRACE_SECS` (ADR 0050) |
| Request timeout, body size limit | have | 30 s timeout (imports/exports/AI exempt), 2 MiB body limit answering 413, standard error JSON (ADR 0050) |
| DB pool sizing and acquire timeout | have | API pool, acquire timeout, per-transaction statement timeout and slow-statement log from env; the worker pool stays fixed at 5 (ADR 0050) |
| Transactional writes, no lost updates | have | `begin_tenant`, row locks, append-only ledgers, reversal |
| Idempotent writes | have | Optional `Idempotency-Key` on every document create POST (replay, 422 on a changed body, 24 h); goods receipts keep their own required-key rule (ADR 0050) |
| Reliable async work | have | Transactional outbox, worker claims in one transaction, webhooks |
| Backups and restore | partial | `scripts/backup.sh`, `restore.sh`; no scheduled backup, no restore drill (N5) |
| Migrations | have | Forward-only numbered SQL; explicit `atlas-api migrate` under an advisory lock, downgrade and edited-migration refusal, expand/contract lint (ADR 0053) |
| Rate limiting | partial | Sign-in (database-backed) and a per-tenant API token bucket, which is in memory so per instance (N2, ADR 0050); no shared limiter yet |

## Scalability

| Practice | Status | Evidence / gap |
|---|---|---|
| Stateless API | have | State in Postgres; tokens are JWTs; refresh tokens in the DB |
| Horizontal scaling | partial | Possible (stateless) but not run: one API instance never limited the tests (Postgres did); several instances and a load balancer are not measured ([capacity](../operations/capacity.md), ADR 0054) |
| Pagination everywhere | have | `limit/offset` and keyset on ledgers; grids are server-paged |
| Tenant isolation | have | RLS on every tenant table, composite FKs |
| Indexes for hot paths | partial | `EXPLAIN (ANALYZE, BUFFERS)` pass at 1 M order lines / 5 M movements: migration 0055 adds two indexes; substring search, sort by total and reports still scan whole tables ([capacity](../operations/capacity.md)) |
| Large tables (ledgers, audit) | missing | No partitioning or archival plan; sizes measured up to 5 M stock movements (3.6 GB), where reports and the hot-product ledger get slow (N3 remainder) |
| Capacity numbers | partial | Measured on one laptop (loopback, 1/2/4 CPU Postgres tiers, three data sizes): users per tier in [capacity](../operations/capacity.md), with what was extrapolated or not measured; `scripts/loadtest.sh` repeats it (ADR 0054) |
| Caching | missing | None; fine until measured (N3) |

## Observability

| Practice | Status | Evidence / gap |
|---|---|---|
| Request id on every request and audit row | have | `RequestId`, audit entries |
| Structured logs | have | `ATLAS_LOG_FORMAT=json` for API and worker; request id on every request line (ADR 0050) |
| Metrics (rate, errors, latency, pool, outbox depth) | have | `GET /metrics`, token-protected Prometheus text, route-template labels (ADR 0050); per-instance counters |
| Distributed tracing | missing | Single service; add later |
| Alert guidance | have | `docs/operations/runbook.md` (N4) |

## Security

| Practice | Status | Evidence / gap |
|---|---|---|
| Authn | have | Atlas's own sign-in (ADR 0046, 0051) |
| Authz | have | Permissions per request, module gating, segregation of duties |
| Audit trail | have | `actor.record` in the same transaction |
| Security headers (CSP, HSTS, nosniff, frame) | partial | API: nosniff, no-referrer, frame DENY, no-store, HSTS on https. Web: frame/nosniff/referrer enforced, CSP in Report-Only until reviewed (N1, ADR 0050) |
| Secrets handling | partial | Env based; no rotation drill; signing-key rotation documented only |
| Dependency and licence audit | missing | No `cargo audit` or `cargo deny` run in `scripts/check.sh` (N5) |
| Input validation, no raw SQL from users | have | Allow-lists in the report engine; bound parameters |

## Maintainability

| Practice | Status | Evidence / gap |
|---|---|---|
| Modular boundaries | have | Domain crates; API handlers per module |
| Decision records | have | ADRs 0001 to 0049 |
| Tests | have | About 280 Rust tests (sqlx), 60 browser specs |
| Local checks instead of CI | have | `scripts/check.sh`, pre-push hook (ADR 0034) |
| Typed API contract | have | OpenAPI committed, client generated |
| Test flake control | partial | Specs share one database; company-wide settings run in a late project (N5) |
| Operations runbook | have | `docs/operations/runbook.md` |
| Upgrade and rollback procedure | have | `scripts/upgrade.sh` (verified backup, migrate, one-at-a-time replace, rollback by restore), `GET /version`, `scripts/test-upgrade.sh`, `docs/operations/upgrades.md` (ADR 0053). Zero-gap rolling update needs 2+ API instances: documented, not scripted |
