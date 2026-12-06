# 0012: Low-stock alerts, and the worker as its own process

Status: accepted (design reviewed with the advisor before building)

## Decisions

- **Reorder level per (warehouse, product)**, in the product's unit, table `reorder_levels`. Stock is per warehouse
  (ADR 0008), so a per-product level could not be compared with a balance. Writes need `reorder_level.write`, are
  audited, and use the same call to create and change. Stock **at or below** the level is low (boundary tested).
- **`stock.moved` is emitted by `atlas_inventory::post`**, the only place stock changes, in the movement's
  transaction. Receipts, reversals and every future source (issues, adjustments, transfers) are covered without each
  remembering to emit an event. A changed level queues `stock.recheck`.
- **The list is a query, the alert is a record.** `GET /stock/low` joins balances and levels, so it is always
  current even if the worker is stopped. `stock_alerts` is the durable history and the future hook for notifications.
- **The consumer re-reads state, it does not apply deltas.** `recheck(warehouse, product)` opens an alert if stock
  is low and none is open, resolves the open one if not. The partial unique index `stock_alerts_one_open` allows one
  open alert per pair. Duplicate, late or out-of-order delivery (ADR 0011 promises none of that is prevented) gives
  the same result. Alert changes are audited with no actor (system).
- **Tenant safety.** The handler takes the tenant from the event and works through `begin_tenant` as `atlas_app`,
  never as `atlas_worker`. It is a separate transaction from drain's "mark published": a crash between them causes
  redelivery, which is why idempotency lives in the database constraint.
- **One dispatcher.** The outbox has one `published_at`, so `atlas_worker::dispatch` is the single consumer and fans out
  to in-process handlers. A failure retries all of them, so every handler must be idempotent. Event types nobody
  handles succeed (otherwise `goods_receipt.*` would burn their attempts); a malformed payload fails and retries.
- **The worker is its own binary (`apps/worker`)**, not a task in the API: it scales and deploys separately, keeps
  the request path clean, and can later get its own database login. It does not run migrations (the API owns them),
  polls every 2 s when idle, backs off 10 s on errors, and stops after the current batch on SIGTERM/Ctrl-C.

## Tested

Alert opens exactly at the level and resolves on recovery; the same events delivered twice leave one alert; raising a
level above stock alerts with no movement; one tenant's levels never alert another; unhandled event types are
published without a failed attempt and malformed ones retry. Mutation check: changing `<=` to `<` fails a test. Run
live: the worker drained 19 old events with no failures and opened the expected alert.

## Known limits

`GET /stock/low` hides inactive products; `recheck` does not look at `active`, so an alert can stay open for a product that was later deactivated. Resolve alerts when a product is deactivated if this matters.

## Not built

Reorder quantity, safety stock, lead-time maths, suggested purchase orders, email/webhook notifications (alert rows are
the hook), per-company defaults, acknowledging an alert, an alert history screen, worker health endpoint and metrics,
a container image and deployment manifest for the worker, a separate database login for it.
