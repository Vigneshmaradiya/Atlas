# 0054: Load testing and capacity numbers

Status: accepted for the N3 slice (product plan), by the product owner's question "how much server does it need, how many users and how much data can it handle".
Source: `docs/architecture/system-design-checklist.md` (Scalability), `docs/operations/capacity.md` (the measurements).

## Context

Atlas had never been load tested; every capacity figure was a guess. The owner needs numbers for sizing a server, and the
measurement must be repeatable by others.

## Decision

1. **A load generator in the workspace**, `tools/loadtest` (package `atlas-loadtest`), a developer tool that is not built into
   the images. It uses `reqwest` and `tokio`, which are already in the tree (reqwest 0.13 with the same features as `atlas-ai`);
   no new dependency enters `Cargo.lock` (only the workspace package itself). Histogram, percentile maths and weighted mix are
   hand-written (about 100 lines, unit tested) instead of adding an HDR histogram crate.
2. **Closed population with a schedule, not a fixed request rate.** N virtual users of one tenant each run a weighted mix of
   realistic actions with think time. Each user's next action is due a think time after the previous one was *due*, so a slow
   server cannot quietly lower the offered load, and the delay is reported as schedule lag. A user still waits for its own
   answer (a person does), so this models people. It does not find the absolute maximum request rate of the API.
   Pass/fail rule: p95 of reads at most 1 s and errors at most 1 %.
3. **Scratch stack only.** `scripts/loadtest.sh` starts its own Postgres container (2 CPU, 4 GB, port 55432), a release API on
   127.0.0.1:3300 and removes both afterwards. `database/seeds/loadtest.sql` fills the database to a named size (scale 1 / 10 /
   100 = small / medium / large) and bypasses triggers for speed; it is for scratch databases only.
4. **Numbers come only from runs.** `docs/operations/capacity.md` labels every figure measured, extrapolated or not measured.
5. **Fix what the measurement shows**, when cheap and safe (see the capacity page for before/after): a batch insert for
   notifications (`notify_each` sent one statement per recipient), a bounded scan for the Home approvals count, a count
   without the running-balance window in the stock ledger, and migration 0055 with the two indexes that
   `EXPLAIN (ANALYZE, BUFFERS)` showed to be missing (default purchase order list; order totals). Every migration index is
   acknowledged for the migration lint (`atlas:contract-ok`) with the measured build time at the large size (0.58 s for both, 333,000 orders and 1,000,000 lines, no other traffic; writes to those two tables wait that long); Atlas
   migrations run in a transaction, so `CREATE INDEX CONCURRENTLY` is not possible and the build blocks writes to that table
   while it runs.

## Consequences

- Capacity statements in the docs are tied to a hardware tier, a data size and a user model that were actually run.
- The Home approvals count is the number of drafts the caller can decide among the OLDEST 200 open drafts (the cap applies
  before the eligibility check), so with more than 200 open drafts it can undercount, and it is exact below that. The exact
  rule needs several queries per draft; moving it into one SQL query shared with `decide` stays a known follow-up (see the
  `shortcut:` note in `approvals.rs`). The approvals inbox page itself still evaluates every draft.
- Capacity statements assume the rate limit is raised: the default per-tenant limit (6000 requests a minute, 100 a second) is
  below what the API and database carried in the tests, so a default install tops out there for one tenant.
- Limits of the method: loopback network (no latency, no TLS), load generator and database on one laptop, synthetic mix, no
  external services (mail, AI, webhooks), no browser rendering time, one tenant.
