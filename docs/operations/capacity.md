# Capacity and sizing

What one Atlas install can carry, from load tests we actually ran ([ADR 0054](../decisions/0054-load-testing.md),
tool and method in [tools/loadtest/README.md](../../tools/loadtest/README.md)). Every figure says whether it was **measured**,
**extrapolated** or **not measured**; if a number is not in the first table below, do not treat it as a promise.

## How to read the numbers

- **"User"** is a person actively working: one action every 5 seconds on average (0.5x to 1.5x), choosing from the mix below. That is
  busy use. A person who is logged in but reading or away costs nothing; so the number of people who can *have an account and sign in
  during the day* is larger than the number below (extrapolated: several times larger, depending on how they work).
- **"Passes"** means: p95 of all read requests (lists, opens, search, reports) at most 1 s, and errors at most 1 %, over 90 s after a 20 s warm-up.
- **Mix** (action weights): home summary 12, purchase order list (paged, sorted, filtered, searched) 20, open an order 12, purchase order
  flow 6 (create a 3-line draft with an Idempotency-Key, approve as another user, receive), stock balances 8, stock ledger page of a hot
  product 8, sales order create and confirm 5, report run 5, global search 10, notifications poll 14.
  About 45 % of requests are cheap (home, notifications, opens), about 10 % are searches and reports that scan large tables.
- **Data sizes**: small = 10,000 purchase order lines, 50,000 stock movements, 20,000 journal lines (database 54 MB);
  medium = 10x (504 MB); large = 100x: 1,000,000 order lines, 5,000,000 stock movements, 2,000,000 journal lines (3.6 GB, 4.7 GB after the tests wrote to it).
  One tenant, 450 users, 200 products (a few hot ones), 4 warehouses, 400 suppliers, 300 customers, dates over 18 months.

## How it was measured (and what that means)

One Apple-silicon laptop (10 cores, 16 GB, macOS) running everything, with other work on it:

- **Postgres 17** in Docker with limits of **2 CPU / 4 GB** (also 1 CPU / 2 GB and 4 CPU / 6 GB for the tier comparison; the Docker VM has 7.8 GB, so
  nothing larger was possible). `shared_buffers=1GB`, `effective_cache_size=3GB`, `max_connections=200`, `work_mem=16MB`. The container is a
  scratch one on its own port; the same settings are in `scripts/loadtest.sh`.
- **API**: the release binary run natively (not in a container), `ATLAS_DB_MAX_CONNECTIONS=20`, `ATLAS_RATE_LIMIT_PER_MIN=0`.
- **Load generator** on the same machine, over loopback, so there is no network latency, no TLS, and the generator competes with the API
  and database for the laptop's CPUs. Numbers on a quiet dedicated server could be better; numbers over a real network add the round trip to every request.
- Synthetic mix, one tenant, no mail, AI, webhooks or browser rendering. Notifications are truncated between levels (each purchase order
  notified all 450 admin users, which a real tenant does not have).

## Measured: users at acceptable latency (2 CPU / 4 GB Postgres, after the fixes)

**Rate limit.** Every run used `ATLAS_RATE_LIMIT_PER_MIN=0`. The default is 6000 requests a minute per tenant (100 a second), below the
95-188 req/s the tests carried, so on a default install **one tenant tops out at about 100 req/s, roughly 400 active users with this mix**,
and gets 429 above that, until the limit is raised. The table is what the system can do with the limit raised.

The small and medium rows and the large row below ran on the build with every fix of the next section except the ledger count; the
400 users at 2.5 s and 1.25 s think-time runs and the hardware tier runs used the final build (they differ only in that ledger query).

| Data size | Users that pass | First level that fails | Reads p95 at the last pass | What gave out first |
|---|---|---|---|---|
| small (54 MB) | 400 (95 req/s); also 400 users at 2.5 s think time (188 req/s), which equals about 800 users at 5 s (that conversion is extrapolated) | 400 users at 1.25 s think time (390 req/s: reads p95 3.2 s) | 129 ms (226 ms at 188 req/s) | Postgres CPU (avg 192 % of 200 %), pool 20/20 busy |
| medium (504 MB) | 150 (35.6 req/s) | 200: reads p95 8.0 s | 146-187 ms | Postgres CPU (avg 173-180 % of 200 %), pool 20/20 busy |
| large (3.6 GB) | about 5 (`5` passes at 982 ms, `2` fails at 1013 ms: the edge) | 10: reads p95 2.9 s; 20: 15 s with 7 % errors | about 1 s | Postgres CPU: reports (aggregate all rows), substring search, sort by total and the stock ledger of a hot product scan large tables |

Between the last pass and the first fail the system does not degrade gently: once Postgres is out of CPU, requests queue in the 20-connection
pool, every action gets slower, and latency jumps from about 150 ms to seconds within one step (medium: 150 users 187 ms, 200 users 8 s).
Watch CPU, do not wait for the slow screens.

### Hardware tiers (medium data, after the fixes)

| Postgres limits | Users that pass | First fail |
|---|---|---|
| 1 CPU / 2 GB | 25 (reads p95 206 ms) | 50 (14.9 s) |
| 2 CPU / 4 GB | 150 (146 ms) | 200 (8.0 s) |
| 4 CPU / 6 GB | 300 (273 ms, Postgres CPU avg 202 % of 400 %) | 400 (3.6 s) |

Roughly 75 active users per Postgres CPU at 2 and 4 CPUs on medium data with this mix (25 at 1 CPU). Only these three tiers were run. The 1 to 2 CPU step is more than
linear (the 1 CPU container also had half the memory and no room for parallel query).

## Measured: before and after the fixes found by the test

The first run (main at commit 91b419a) failed already at 10 users on medium data. Findings and fixes (ADR 0054):

| Finding (measured) | Fix | Result |
|---|---|---|
| Home summary evaluated every draft purchase order for "approvals waiting" (4 queries each, 666 queries for 666 drafts at small). Home took 340 ms on small, 3.5 s on medium, and timed out at 30 s (HTTP 503) on large | the count looks at the oldest 200 drafts only (`waiting_count`) | large: 140 ms for one user (before: 30 s timeout) |
| Creating a purchase order sent one notification INSERT per approver (450 statements); `po_create` p95 121 ms at 50 users | `notify_each` is one INSERT ... SELECT unnest | `po_create` p95 50 ms at 50 users, 25 ms at 400 |
| Default purchase order list sorted all orders; status tabs scanned all orders of the status (plans from `EXPLAIN (ANALYZE, BUFFERS)` at large: 83 ms and 30 ms) | migration 0055: index `(tenant_id, created_at DESC, number DESC)` | DB time 0.8 ms and 4 ms; API 12 ms |
| Order totals read order lines through the heap | migration 0055: covering index `(tenant_id, purchase_order_id) INCLUDE (line_total, tax_amount)` | sorting 334,000 orders by total 1.2 s to 0.75 s (still O(n)) |
| Stock ledger page counted rows through the running-balance window over the whole history | plain `count(*)` for the total | 5 requests, hot product (25,000 movements): about 0.10 s to 0.08 s |

Row-level security does not defeat these indexes: every plan shows the tenant condition (`tenant_id = current_setting('app.tenant_id')`)
used as the leading index condition (`Index Cond: (tenant_id = ... AND status = 'approved')`). Migration 0055 built both indexes in 0.58 s on
the large database (19 MB and 65 MB) with no other traffic; a write to those two tables waits that long while it runs (migrations run in a
transaction, so `CONCURRENTLY` is not possible).

Before and after, 2 CPU / 4 GB, reads p95 (ms), same mix:

| Data / users | before | after |
|---|---|---|
| small, 10 | 299 | 121 |
| small, 50 | 350 | 125 |
| small, 100 | 372 | 117 |
| small, 200 | 449 | 114 |
| small, 400 | 1,384 (fail; pool 20/20 busy, Postgres CPU 147 %) | 129 (pass) |
| medium, 10 | 2,840 (fail) | 146 |
| large, 10 | 29,595 (fail, 8 % errors) | 2,930 (fail) |

## Still slow at large size (not fixed)

At 1 M order lines and 5 M stock movements one user already feels these (single-user times, 2 CPU Postgres, measured):
purchase order list with `sort=total` 0.8 s; list with a search text 0.25 s; global search 0.4 s (substring `ILIKE` over journals and orders is a
sequential scan; the fix is `pg_trgm` GIN indexes, which need that extension); stock ledger page of a hot product 0.1 s; reports over the
journal or the stock ledger 0.7-1.8 s (they aggregate every row; the 8 s statement limit applies); the approvals inbox page and the Home
count still evaluate drafts one by one (Home is capped, the inbox page is not). These are the next things to do before promising large-data numbers.

## Memory, start, disk (measured)

- **API instance**: release binary 32.4 MB (30.9 MiB). Cold start to a 200 from `/readyz` (database reachable, migrations current): 0.06-0.10 s (3 runs each on the small and the
  large database, binary started directly, migrations already applied; a start that has to apply migrations takes as long as they do, 0.58 s for 0055 at large). Idle resident memory 3 s after start: 11-33 MB. Under load the resident size reached 150-176 MB at the most (pool of 20, 400 users) and
  did not grow with more users or more data. Plan 256 MB per API instance.
- **API CPU**: 19 % of one core at 400 users (95 req/s), 50 % at 188 req/s. The API is not the limit; Postgres is.
- **Postgres**: memory used by the container 0.23 GB (small, idle-ish) to 1.6 GB (large under load) with `shared_buffers` 1 GB. Connections in use: at most 28 (pool 20 plus
  background ones). The pool reached 20/20 at every failing level.
- **Disk**: small 54 MB, medium 504 MB, large 3.6 GB. Each additional bundle of 10,000 order lines + 50,000 stock movements + 20,000 journal lines
  costs about 36 MB including indexes (large minus medium divided by 90). Audit logs, the outbox and attachments were not part of the seeded data.

## What scales out (design, not measured)

- **API instances** are stateless (sessions in Postgres, JWTs); to add capacity add instances behind a load balancer. This was **not run**.
  Constraints that follow from the code: the rate limit and the metrics counters are per instance ([runbook](runbook.md)); each instance holds up to
  `ATLAS_DB_MAX_CONNECTIONS` connections, so keep instances x pool below Postgres's `max_connections` (default 100) with room for the worker and tools.
  Given the measurements, one API instance at pool 20 was never the bottleneck up to 188 req/s; add API instances for availability first.
- **Postgres** is where the CPU goes. Put it on its own host with the CPUs the table above suggests, local SSD, and the memory for the working set
  (large data: the 4.7 GB database was served from a 4 GB container with `shared_buffers` 1 GB; it ran, but index and heap reads dominated).
  Read replicas, partitioning of the ledgers and audit, and archival are **not implemented and not measured**.
- **Workers** (outbox, mail, imports) were not under load; the outbox backlog was small throughout.

## What to watch (`GET /metrics`, see the runbook)

- `db_pool_connections{state="active"}` equal to `max` for more than a few seconds: the pool is saturated; this was the signature at every failing level.
- `http_request_duration_seconds` p95 per route climbing, and 503 `unavailable` (request timeout) or 5 s pool acquire timeouts.
- Postgres CPU: sustained above 70 % of its limit is where the tests turned from fast to failing within one step. Add CPU before that.
- `outbox_pending` growing.

## Measured / extrapolated / not measured

| Statement | Status |
|---|---|
| Users passing at small, medium, large data on 2 CPU / 4 GB (table above) | measured |
| Users passing on 1 CPU / 2 GB and 4 CPU / 6 GB at medium data | measured |
| Before/after of the four fixes | measured |
| API memory, binary size, cold start (small database), idle memory | measured (cold start: one sample) |
| Disk per bundle of documents | measured (derived from three database sizes) |
| Concurrent accounts (not active users) several times the active number | extrapolated |
| Linear scaling beyond 4 CPU or 6 GB, or to other data sizes between the three | extrapolated |
| Adding API instances raises throughput | extrapolated (stateless design, never run) |
| Behaviour over a real network, with TLS, a reverse proxy, a separate Postgres host | not measured |
| Browser rendering time and the web server | not measured |
| More than one tenant at once, write-heavy bulk imports/exports, workers, mail, AI, webhooks, backups under load | not measured |
| Partitioning, archival, read replicas, caching | not implemented, not measured |
| A different mix (for example report-heavy) | not measured; reports and search are the expensive actions |
