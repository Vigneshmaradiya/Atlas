# 0008: Outbox delivery (`drain`) and the worker database role

Status: accepted (resolves item 3 of the first architecture review)

## Decision

- `atlas_reliability::drain(pool, batch, max_attempts, handler)` delivers unpublished outbox events to a handler.
  A worker process calls it in a loop; any number of workers can run.
- **Own role.** Events of all tenants must be readable by one worker, which the tenant-scoped `atlas_app` role (RLS)
  cannot do. Migration 0015 adds `atlas_worker`: `SELECT` on `outbox_events` (policy `worker_all`) and `UPDATE` on
  only `published_at`, `attempts`, `last_error`. It has no access to business tables and cannot rewrite an
  event's payload. A trigger makes `published_at` set-once.
- **Claiming.** One event per transaction with `FOR UPDATE SKIP LOCKED`: two workers never take the same event and
  never wait for each other; a crash releases the claim.
- **Delivery is at-least-once.** If a consumer acts and the worker crashes before commit, the event is delivered
  again. The consumer dedupes on `Event.id`. Events carry `schema_version` (default 1) so payloads can evolve.
- **Failures.** A handler error records `last_error` and counts an attempt; at `max_attempts` the event is skipped
  so one bad event cannot block the queue. A failed event is not retried within the same `drain` call.
- **No ordering guarantee** across workers or retries; consumers must tolerate out-of-order events of one aggregate.

## Tested

Delivery across tenants without repeats; retry limit with other events still flowing; two concurrent workers share
nothing; a worker is not blocked by another worker's in-flight event (fails if `SKIP LOCKED` is removed); the
worker role cannot read business tables or edit payloads; a published event cannot be reopened.

## Not built

- **No process runs `drain` yet and no consumer exists.** Wiring it into the API or a separate binary waits for the
  first consumer: running it now would mark events published into nothing.
- Backoff between retries, a dead-letter view or alert for events at their attempt limit, metrics.
- Cleanup of old published events (retention, ADR 0002) and partitioning.
- A production login for the worker: `atlas_worker` is `NOLOGIN`, like `atlas_app`; the deployment grants it to its
  own login role.
