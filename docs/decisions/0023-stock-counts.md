# 0023: Stock counts and adjustments

Status: accepted. Third step of MM completion in [0020](0020-sap-style-module-map.md). A count compares what is on the shelf with
what the books say and posts the difference. A one-off adjustment (damage, scrap, found stock) is a count of one product with a
reason; there is no second document type.

## Decision

- **Document.** `stock_counts` (number `SC-000001` per company, one warehouse, status, reason, who created, who posted) and
  `stock_count_lines` (product, `expected_quantity`, `counted_quantity`). Statuses: `open -> posted | cancelled`.
- **Open.** Creating a count lists the warehouse's products with stock (or the products asked for, which may have none) and
  freezes each line's expected quantity as it was then. While open, only the counted quantities and the reason change.
- **Variance is applied as a delta, not as an overwrite.** Posting adds `counted - expected` to the stock that is there now.
  Receipts or issues made between opening and posting are kept; overwriting the balance with the counted figure would erase them.
  A delta that would take stock below zero is refused (409), nothing posted.
- **Posting needs someone else.** The person who opened a count cannot post it (segregation of duties, as for orders and
  requisitions). Every line must be counted first; a line not worth counting is removed while the count is open.
- **Ledger.** Each non-zero variance is one signed `adjustment` movement with source `stock_count`; the document keeps the
  expected and counted figures as the evidence. Posted counts are immutable (status guard and frozen lines, in the database).
- **Permissions.** `stock.count` opens, edits and cancels counts (storekeeper); `stock.post_count` posts them (approver). Both
  belong to inventory through the `stock` prefix; reading needs `stock.read`.
- **Events.** Each movement already emits `stock.moved`. No new public webhook event.

## Not in this version

Freezing stock during a count (a count is a snapshot plus delta instead), cycle-count schedules, count by location or batch, a
tolerance above which a second approval is needed.
