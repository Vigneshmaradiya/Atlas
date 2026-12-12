# System design checklist

Audited 2026-12-12 against the code on `main` (not against intentions). Status: **have**, **partial**, **missing**.
Each missing or partial row is a work package in `docs/strategy/product-plan.md` workstream N.

## Reliability

| Practice | Status | Evidence / gap |
|---|---|---|
| Health check | partial | `GET /health` checks the database. No liveness/readiness split (N1) |
| Graceful shutdown | partial | Worker drains on SIGTERM. The API does not (N1) |
| Request timeout, body size limit | missing | No tower-http layers (N1) |
| DB pool sizing and acquire timeout | partial | Fixed 10 (API) and 5 (worker); not configurable, no acquire or statement timeout (N1) |
| Transactional writes, no lost updates | have | `begin_tenant`, row locks, append-only ledgers, reversal |
| Idempotent writes | partial | `Idempotency-Key` on purchase-order create only (N2) |
| Reliable async work | have | Transactional outbox, worker claims in one transaction, webhooks |
| Backups and restore | partial | `scripts/backup.sh`, `restore.sh`; no scheduled backup, no restore drill (N5) |
| Migrations | have | Forward-only numbered SQL, run on start, scratch-DB tested |
| Rate limiting | partial | Sign-in only. No per-tenant API limit (N2) |

## Scalability

| Practice | Status | Evidence / gap |
|---|---|---|
| Stateless API | have | State in Postgres; tokens are JWTs; refresh tokens in the DB |
| Horizontal scaling | partial | Possible (stateless) but untested, and no load balancer story beyond Caddy (N3) |
| Pagination everywhere | have | `limit/offset` and keyset on ledgers; grids are server-paged |
| Tenant isolation | have | RLS on every tenant table, composite FKs |
| Indexes for hot paths | partial | Added per feature; no query review or `EXPLAIN` pass (N3) |
| Large tables (ledgers, audit) | missing | No partitioning or archival plan (N3) |
| Capacity numbers | missing | Never load-tested; any figure is a guess (N3) |
| Caching | missing | None; fine until measured (N3) |

## Observability

| Practice | Status | Evidence / gap |
|---|---|---|
| Request id on every request and audit row | have | `RequestId`, audit entries |
| Structured logs | partial | Plain `tracing_subscriber::fmt`; no JSON mode (N4) |
| Metrics (rate, errors, latency, pool, outbox depth) | missing | None exposed (N4) |
| Distributed tracing | missing | Single service; add later |
| Alert guidance | missing | No runbook (N4) |

## Security

| Practice | Status | Evidence / gap |
|---|---|---|
| Authn | have | Native sign-in (ADR 0046) or OIDC |
| Authz | have | Permissions per request, module gating, segregation of duties |
| Audit trail | have | `actor.record` in the same transaction |
| Security headers (CSP, HSTS, nosniff, frame) | missing | Set at the proxy at best (N1) |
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
| Operations runbook | missing | Only `install.md` (N4) |
| Upgrade and rollback procedure | missing | Forward-only migrations need a documented rollback-by-restore path (N5) |
