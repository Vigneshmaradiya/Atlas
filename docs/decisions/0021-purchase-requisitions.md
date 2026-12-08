# 0021: Purchase requisitions

Status: accepted. First step of MM completion in [0020](0020-sap-style-module-map.md). A requisition is an internal request to buy
("we need 40 of this by the 15th"). It is not a commitment to a supplier: a buyer later turns an approved one into a purchase order.

## Decision

- **Documents.** `purchase_requisitions` (company, deliver-to warehouse, needed-by date, reason, status, who created and who decided)
  and `purchase_requisition_lines` (one line per product, quantity in the product's own unit; unit conversion is not offered here).
  Numbers `PR-000001` per company, from the same gapless sequence mechanism as orders.
- **Status.** `draft -> submitted -> approved | rejected`, `approved -> converted`, and `draft | submitted | approved -> cancelled`.
  Only a draft can be edited (header and lines are replaced together, like an order draft). A database trigger enforces the allowed
  moves and freezes the lines outside a draft, so no code path can bypass them.
- **Approval is one step in this version.** `requisition.approve` is needed; the creator cannot approve their own (segregation of
  duties, as for orders); a rejection needs a reason. The multi-step policy of [0017](0017-approval-workflow.md) is not generalised
  here; that is a named follow-up, not a hidden gap.
- **Conversion calls the order code.** `convert` builds a `PurchaseOrderInput` and calls `procurement::create`, so unit resolution,
  reference checks, numbering, custom fields and audit are the order's own, never a copy. The caller supplies what a requisition
  does not know: the supplier, a unit price per line, optionally currency, tax, expected date, notes and the order's custom field
  values (a required order field would otherwise make conversion fail). The whole requisition becomes one draft order. Partial
  conversion and merging several requisitions into one order are not in this version.
- **The link lives on the requisition** (`purchase_order_id`), not on the order lines, because editing a draft order replaces its
  lines. A requisition converts exactly once: the row is locked and moved `approved -> converted` in the same transaction as the
  order is created, and a second attempt is refused.
- **Cancelling the order gives the requisition back.** When the order is cancelled the requisition returns to `approved` with the
  link cleared, audited as `purchase_requisition.reopened`, so the need is never lost.
- **Permissions.** `requisition.read` (part of every read role), `requisition.write` (buyer), `requisition.approve` (approver).
  Converting needs `purchase_order.write`. The prefix `requisition` belongs to the procurement module, so switching procurement off
  removes them with the rest.
- **Events.** No outbox event and nothing in the public webhook catalogue ([0019](0019-signed-webhooks.md)): a requisition is
  internal. It can be added deliberately later.

## Not in this version

Multi-step approval, partial conversion, merging requisitions, preferred-supplier suggestion, requisition-level budgets (they need
controlling), and a unit other than the product's own.
