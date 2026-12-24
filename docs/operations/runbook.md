# Operations runbook

For whoever runs Atlas. Install and upgrade steps are in [install.md](install.md); sizing is in [capacity.md](capacity.md); the design behind this page is
[ADR 0024](../decisions/0024-engineering-foundations.md).

## Settings

All optional; the defaults suit one small instance.

| Variable | Default | What it does |
|---|---|---|
| `ATLAS_REQUEST_TIMEOUT_SECS` | 30 | Longest an API request may run (503 after). 0 = off. Imports, exports and `/ai/` are exempt |
| `ATLAS_MAX_BODY_BYTES` | 2097152 | Largest request body (413 above) |
| `ATLAS_DB_MAX_CONNECTIONS` | 10 | API pool size |
| `ATLAS_DB_ACQUIRE_TIMEOUT_SECS` | 5 | How long a request waits for a free connection before failing |
| `ATLAS_DB_STATEMENT_TIMEOUT_MS` | 15000 | Per-statement limit inside tenant transactions. 0 = off. Reports use 8 s, imports none |
| `ATLAS_DB_SLOW_MS` | 500 | Statements slower than this are logged at WARN |
| `ATLAS_RATE_LIMIT_PER_MIN` | 6000 | Requests per minute per tenant (429 with `Retry-After`). 0 = off |
| `ATLAS_SHUTDOWN_GRACE_SECS` | 20 | How long SIGTERM waits for in-flight requests |
| `ATLAS_METRICS_TOKEN` | unset | Bearer token for `GET /metrics`. Unset: the endpoint answers 404 |
| `ATLAS_LOG_FORMAT` | text | `json` for one JSON object per log line (API and worker) |
| `ATLAS_PUBLIC_URL` | required (native sign-in) | An `https://` address also turns on the HSTS header |

## Probes

- `GET /livez`: 200 while the process runs. Does not touch the database. Use it for restart decisions only.
- `GET /readyz`: 200 when the database answers and the applied migrations reach the newest this build ships; otherwise 503.
  Use it to decide whether to send traffic. When it is 503, `reason` says which check failed in plain words (no addresses or secrets):
  the database does not answer, or the schema is behind this build (run `atlas-api migrate`). Example body:

  ```json
  {"status":"ready","database":true,
   "migrations":{"applied":54,"expected":54},
   "outbox":{"pending":3,"oldest_age_seconds":2,"dead":0,"lagging":false}}
  ```

  `outbox` is reported, never fails readiness. `lagging` is true above 1000 waiting events or when the oldest has waited more than
  5 minutes. `dead` counts events that used up their retries (see `last_error` in `outbox_events`).
- `GET /health`: the older database check, kept for existing monitors.

## What to monitor

Scrape `GET /metrics` (Prometheus text, `Authorization: Bearer $ATLAS_METRICS_TOKEN`):

| Series | Use |
|---|---|
| `http_requests_total{route,method,status}` | traffic and error rate per route template (never the raw path) |
| `http_request_duration_seconds_bucket{route,method,le}` | latency percentiles per route |
| `db_pool_connections{state="idle\|active\|max"}` | pool saturation |
| `outbox_pending` | worker backlog (-1 means the count itself failed) |
| `idempotency_replays_total` | how often clients retry safely |
| `rate_limited_total` | tenants hitting their limit |

Counters live in each API instance's memory and restart from zero with it; Prometheus handles that (`rate()`/`increase()`).

## Suggested alerts

| Alert | Condition | First look |
|---|---|---|
| API not ready | `/readyz` not 200 for 2 minutes | below: database, migrations |
| 5xx rate | `sum(rate(http_requests_total{status=~"5.."}[5m])) / sum(rate(http_requests_total[5m])) > 0.02` | logs by `request_id` |
| Slow API | p95 of `http_request_duration_seconds` over 2 s for 10 minutes | slow-statement WARN lines |
| Pool nearly exhausted | `db_pool_connections{state="active"} / db_pool_connections{state="max"} > 0.9` for 5 minutes | pool exhausted |
| Outbox backlog | `outbox_pending > 1000` for 10 minutes, or `/readyz` `outbox.lagging` | outbox backlog |
| Rate limiting | `increase(rate_limited_total[10m]) > 0` | is one tenant looping, or is the limit too low |
| Backup missing | no new file from `scripts/backup.sh` in 26 hours | [install.md](install.md) |

## Common failures

**Pool exhausted.** Symptoms: 503 "unavailable" and slow requests, `active` close to `max`, log lines about acquiring a connection.
Check for slow statements (WARN lines with the SQL) and long transactions in Postgres (`pg_stat_activity`). Short term raise
`ATLAS_DB_MAX_CONNECTIONS`, staying under Postgres `max_connections` divided by the number of API instances (the worker uses 5).
A request waits at most `ATLAS_DB_ACQUIRE_TIMEOUT_SECS`, then fails fast instead of piling up.

**Migrations failed.** The API runs the migrations on start (unless `ATLAS_AUTO_MIGRATE=false`; then `atlas-api migrate` does,
see [upgrades.md](upgrades.md)) and exits if one fails, so the new version never becomes ready; the old instances keep serving.
Each migration is one transaction, so a failed one left nothing behind. Read the error in the log, fix forward with a new numbered
migration (applied migrations are never edited). `/readyz` shows `applied` below `expected` when a database was not migrated.

**API refuses to start: "database is newer" or "edited after it was applied".** The first is a downgrade attempt (an older
image against a database a newer one migrated): run a version at least as new, or restore a backup from before. The second means
a migration file changed after it ran: restore the original file. Both are deliberate refusals; nothing was modified.

**An upgrade failed.** `scripts/upgrade.sh` prints the database state and the way back; `./scripts/upgrade.sh --rollback`
restores the backup it took first; `--rollback --images-only` only starts the previous images and is allowed only when that upgrade
applied no migrations. `deploy/.upgrade-state` has the details.

**Signing key missing.** With native sign-in the API refuses to start without `ATLAS_SIGNING_KEY` or `ATLAS_SIGNING_KEY_FILE`
(a PEM; make one with `openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:3072`). A changed key signs out everyone: tokens
signed by the old key stop verifying. Keep the key in your secret store and mount the same one on every instance.

**Outbox backlog.** Events wait for the worker. Check that the worker container runs (`docker compose ps`), read its log for
`drain failed` or webhook errors, and look at `outbox_events` rows with `attempts >= 5` (dead: they are left for inspection with
`last_error`; fix the cause, then reset `attempts` to retry). The API is not affected: sales and stock keep working.

**A client gets 429.** The tenant used its per-minute allowance. `Retry-After` says when. Raise `ATLAS_RATE_LIMIT_PER_MIN` if the
load is legitimate (an integration, an import script).

**A client gets 503 after 30 s.** The request timeout cut it off and its transaction was rolled back; nothing was half-written.
Find the slow route in the duration histogram. Long jobs belong on the exempt paths (imports) or in the worker.

**Retrying creates**: send an `Idempotency-Key` header (1-64 of letters, digits, `_ . : -`) on POST creates (purchase orders,
requisitions, quotations, sales orders, deliveries, invoices, payments, receipts, journal entries, stock transfers). The same key
and body within 24 hours returns the first answer with `Idempotent-Replay: true`; the same key with a different body is 422.

## Backup and restore

`scripts/backup.sh` and `scripts/restore.sh`, described in [install.md](install.md). `scripts/upgrade.sh` takes and verifies a
backup before every upgrade and keeps the newest 5 (`--prune` removes older ones). Restore into a scratch database first and
check `/readyz` before pointing traffic at it.

## Scaling notes

- The API is stateless (state is in Postgres, tokens are JWTs): run several instances behind a load balancer and send `/readyz`
  as the health check. Keep Postgres connections within `max_connections`: instances x `ATLAS_DB_MAX_CONNECTIONS` + worker.
- **The rate limit and the metrics counters are per instance.** With N instances a tenant can send up to N times
  `ATLAS_RATE_LIMIT_PER_MIN`; set the value to the per-instance share you want, or put a shared limiter at the proxy. Scrape every
  instance, not only one.
- Run one worker for now; several are safe (events are claimed with `SKIP LOCKED`) but not yet needed.
- On deploy, `docker stop` sends SIGTERM: the API stops accepting, finishes in-flight requests (up to
  `ATLAS_SHUTDOWN_GRACE_SECS`) and exits. Set the orchestrator's stop timeout above that value.
- Behind a TLS proxy set `ATLAS_PUBLIC_URL` to the https address so HSTS is sent, and `ATLAS_TRUST_PROXY` so client addresses
  (sign-in limits) are the real ones.
