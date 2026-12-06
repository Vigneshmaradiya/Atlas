# 0006: Goods receipts, stock ledger, idempotency, outbox

Status: accepted

- **One transaction** (`atlas_procurement::receive`): claim idempotency key -> lock order and lines -> check
  quantities -> receipt + lines -> ledger movements and balances (`atlas_inventory::post`) -> order received
  quantities and status -> audit -> outbox event. Any failure rolls back everything, including the key.
- **Ledger is the truth, balances are a projection.** `stock_movements` is append-only (trigger, even for the owner).
  `stock_balances` is updated only by `atlas_inventory::post`, in the same transaction; a test asserts
  `sum(ledger) = sum(balances)`. Balances cannot go negative (CHECK).
- **Quantities are in the product's unit.** Receipts, ledger and `received_quantity` use the base unit.
- **Idempotency**: `Idempotency-Key` header is required. The request body is stored as JSON; the same key with
  the same body replays the original receipt (HTTP 200, no new stock), with a different body is a 409. Keys are
  scoped per purchase order and tenant. Concurrent duplicates serialise on the key row.
- **Outbox**: `outbox_events` rows are written with the change. No worker yet; `published_at` stays null until one
  exists (it will need an UPDATE grant). Nothing consumes events today.
- **Over-receipt** is blocked (409 with the quantity left) and also by a database CHECK.
- **Not built (deliberately):** receipt reversal/return (correction is a reversing movement, a later step),
  stock issue/transfer/adjustment screens, per-line receipt notes, idempotency-key expiry/cleanup.
