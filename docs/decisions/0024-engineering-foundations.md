# 0024: Engineering foundations (API hardening, idempotency, rate limit, metrics)

Status: accepted for the foundation slice (product plan N1, N2, N4), by the product owner's instruction.
Source: `docs/architecture/system-design-checklist.md`.

## Context

The audit found the API correct but thin on operations: no request timeout, no liveness/readiness split, no graceful shutdown,
a fixed DB pool, `Idempotency-Key` only on goods receipts, no per-tenant rate limit, no metrics, no runbook.

## Decision

**N1 hardening** (one function, `hardening::layers`, wraps the router; `main.rs` gets one line):

- **Request timeout** (`ATLAS_REQUEST_TIMEOUT_SECS`, default 30; 0 turns it off), hand-written with `tokio::time::timeout`, so the
  answer is the standard error JSON (503 `unavailable`). tower-http's `TimeoutLayer` has an empty body. `/imports`, `/exports` and `/ai/`
  are exempt: an import is one long transaction, and the AI call has its own timeout.
- **Body limit**: axum's `DefaultBodyLimit` (2 MiB) is already in force and unchanged; imports (5000 rows) and the 512 KB logo fit,
  so no route needs its own. `ATLAS_MAX_BODY_BYTES` makes it explicit. Oversized bodies now answer 413 `payload_too_large` (before,
  `ApiJson` turned every rejection into 422).
- **Compression** gzip and br with tower-http's `CompressionLayer`. This is the one reason for the dependency: correct content
  negotiation, streaming and `Vary` handling are not worth re-writing. tower-http 0.6 is already in `Cargo.lock` (via reqwest);
  the features `compression-gzip` and `compression-br` add the `brotli` crate. Timeouts, limits and headers stay hand-written.
- **Security headers** on API responses: `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`,
  `X-Frame-Options: DENY`, `Cache-Control: no-store` on JSON responses that set no cache header themselves (the logo keeps its own),
  `Strict-Transport-Security` only when `ATLAS_PUBLIC_URL` is https. The web app sends `X-Frame-Options`, nosniff, Referrer-Policy and a
  `Content-Security-Policy-Report-Only` (Next's dev server needs `eval` and Base UI positions popups with inline styles, so an
  enforced CSP would risk breaking the app; tighten it after reading real reports).
- **Graceful shutdown**: SIGTERM/Ctrl-C stops accepting, drains in-flight requests, and gives up after `ATLAS_SHUTDOWN_GRACE_SECS` (20).
- **`/livez`** (process answers) and **`/readyz`** (database answers, applied migrations reach the newest this binary knows;
  the outbox backlog, its oldest age and the dead events are reported but never fail it: a stuck worker is an alert, not a reason
  to pull the API out of rotation). `/health` stays.
- Dependencies, each with its reason: `tower-http` (compression, above), `tracing-subscriber` feature `json` (JSON logs, below), and `log`
  in `atlas-database` only for the `LevelFilter` type that sqlx's slow-statement setting takes (already in the tree).
- **Pool and statements**: `ATLAS_DB_MAX_CONNECTIONS` (10), `ATLAS_DB_ACQUIRE_TIMEOUT_SECS` (5), `ATLAS_DB_STATEMENT_TIMEOUT_MS` (15000,
  set per transaction in `begin_tenant` with `set_config(..., true)`; 0 turns it off). Reports set their own 8 s after it. Imports call
  `atlas_database::no_statement_timeout` explicitly. sqlx already logs statements slower than 1 s at WARN; `ATLAS_DB_SLOW_MS` (500) moves that line.

**N2 idempotency and rate limit**

- Existing table `idempotency_keys` (tenant RLS, primary key `(tenant_id, scope, key)`, `expires_at`) is reused. Migration 0054
  only adds `response_status` and `response_body` (nullable), so no new grants or policies. A generic key is stored with a 24 h expiry
  (goods receipts keep 7 days) and the worker purges expired rows hourly, tenant by tenant (the worker role has no policy on it).
- It is **not** a middleware: a middleware would need its own transaction (two pool connections per request) or would race.
  Instead the `IdemJson<T>` extractor reads the optional header (1-64 of letters, digits, `_ . : -`, else 422) and the body, and
  `idempotency::begin` / `Idem::finish` run **inside the handler's own tenant transaction**: claim the key, do the work, store the
  response, commit together. Two concurrent requests with one key queue on the primary key, the second then replays. A failed request
  rolls the claim back, so it can be retried. `begin` runs **after** `authorize`, so nobody can replay a response they could not create.
- The scope is `METHOD path` including path parameters, so the same key on two different orders is two requests.
- Same key + same body replays the stored status and body with `Idempotent-Replay: true`. Same key + a different body (compared as
  JSON, as the table already does, instead of a hash: no new dependency) is **422**. Key absent: today's behaviour.
- Applied to POST purchase-orders, purchase-requisitions, quotations, sales-orders, sales-orders/{id}/deliveries, customer-invoices,
  customer-receipts, supplier-invoices, supplier-payments, journal-entries, stock-transfers. Goods receipts already have a stricter
  mechanism (key required, mismatch is 409); it is left as is so its tests and clients keep working.
- **Per-tenant rate limit**: an in-memory token bucket per tenant (`ATLAS_RATE_LIMIT_PER_MIN`, default 6000, capacity = one minute's
  allowance; 0 turns it off), checked once the caller's tenant is known (`AuthUser`). 429 `rate_limited` with `Retry-After`. It is
  **per API instance**: with N instances a tenant can use N times the limit. A shared limiter (Postgres or Redis) is deferred until
  the API runs on several instances behind one tenant's traffic. Sign-in keeps its own database-backed limits.

**N4 observability**

- `GET /metrics`, Prometheus text format written by hand (a metrics crate is not worth a dependency for six series). Disabled (404)
  unless `ATLAS_METRICS_TOKEN` is set; then it needs `Authorization: Bearer <token>`. Series: `http_requests_total{route,method,status}`,
  `http_request_duration_seconds` histogram by route template (the matched route, never the raw path, so ids cannot explode the labels;
  unmatched requests are `unmatched`), `db_pool_connections{state}`, `outbox_pending`, `idempotency_replays_total`, `rate_limited_total`.
  Counters live in memory per instance and reset on restart, as Prometheus expects.
- `ATLAS_LOG_FORMAT=json` switches `tracing_subscriber` to JSON lines (feature `json`, which adds `tracing-serde`; needed for log shippers
  to parse fields without regexes). Default stays human-readable.
- `docs/operations/runbook.md`: what to watch, alerts, failures.

## Addendum: the error body (error handling, 2026)

The envelope stays `{"error": {"code", "message"}}`; every key added since is optional, so older clients are unaffected:
`request_id` (the same id as the `x-request-id` header, added in one place, the request-id middleware, to every JSON error including
the timeout and body-limit answers), `field` (a 422 about one input: its key in the request body) and `permission` (a 403: what the
caller lacks). A 5xx still carries only `internal server error`; the detail is in the log under the request id. A 429 from the tenant
allowance has `Retry-After`; the sign-in, sign-up and demo-start lockouts (also 429 `rate_limited`) send the whole window (15 minutes, 1 hour) as an upper bound, since their window rolls and the exact remainder is not tracked; the hourly e-mail limit sends the exact wait until its oldest counted mail turns an hour old.

## Consequences

- One migration (0054, two nullable columns). Existing clients are unaffected: every new behaviour is opt-in (the key header) or a
  generous default.
- Limits and metrics are per instance. Scale horizontally by running more API instances; the limiter and counters are not shared.
- The enforced CSP for the web app is a follow-up once Report-Only shows no violations.
