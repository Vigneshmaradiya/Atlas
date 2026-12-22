# 0004: Goods receipts, stock ledger, idempotency, outbox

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

## Addendum: reversing a receipt

- `reverse` takes a whole receipt back in one transaction: counter-movements (`movement_type = 'reversal'`), received
  quantities and order status go back (`received -> partially_received -> approved`; migration 0012 allows these moves),
  and a row in `goods_receipt_reversals` records who, when and why. Original movements are never edited.
- One reversal per receipt (UNIQUE), idempotent with its own `Idempotency-Key`, own permission `goods_receipt.reverse`.
- If the stock already left the warehouse the reversal is refused (409) and nothing changes.
- Partial reversal of a receipt, and returns that are not tied to a receipt, are not built.
- Bug found by this work: `atlas_inventory::post` used an upsert for every posting, and Postgres checks the proposed
  row's `quantity >= 0` before looking at the conflict, so any stock-out failed. Outgoing postings now use an UPDATE.
