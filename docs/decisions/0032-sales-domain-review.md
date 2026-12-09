# 0032: Sales (SD) domain review

Status: **accepted for the foundation slice by the product owner's instruction (2026-12-09 goal: SAP-replaceable ERP); no
sales, pricing or tax domain expert has reviewed it; no compliance claim.** The domain-review gate in
[0020](0020-sap-style-module-map.md) was waived for the foundation slice only. Everything outside the slice (pricing rules,
tax, billing, receivables, returns, credit management beyond one limit) still needs a named reviewer.

## Why Sales needs a review

Sales documents become customer-facing commitments: a quotation is an offer, an order is a contract, a delivery moves stock the
company owns, and an invoice (not built here) is a legal and tax document. Prices, taxes, credit terms and delivery terms differ
by country and industry. This ADR picks neutral defaults to unblock the foundation and lists what a qualified person must decide.

## Answers for the foundation slice (jurisdiction-neutral defaults)

These are defaults, not advice. They are not reviewed.

1. **Pricing:** simple. The user types a unit price on each line (4 decimals); the line total is rounded to 2 places, half away
   from zero, as on purchase orders. No price lists, discounts, surcharges, customer-specific prices or price history. A quotation's
   prices are copied onto the order, never recomputed.
2. **Tax:** out of scope. No tax rate or tax amount on any sales document. Totals are before tax.
3. **Currency:** one currency per document (3-letter code, default INR as purchasing). No rates or conversion. A customer's credit
   limit is a single number; the credit check only counts orders in the same currency as the order being confirmed.
4. **Quotations:** `draft -> sent -> accepted | rejected | expired`. A draft is editable; once sent it is frozen. Accepting is
   refused after the valid-until date; expiry is an explicit action (no scheduler yet). One sales order per accepted quotation; the
   order copies customer, warehouse, currency and lines.
5. **Sales orders:** `draft -> confirmed -> partially_delivered -> delivered`, or `cancelled` from draft or confirmed (not after any
   delivery; reverse the deliveries first). Created directly or from an accepted quotation. Reversing deliveries moves the status
   back.
6. **Credit limit:** on confirm, the customer's open undelivered value (undelivered quantity x price on their confirmed and
   partly delivered orders, same currency) plus the order being confirmed must not exceed the limit, else 409. No limit set means
   no check; limit 0 means no credit. A person with `sales_order.credit_override` may confirm anyway by giving a reason (1-500
   characters), which is stored on the order and in the audit entry. The customer row is locked during the check so two
   simultaneous confirmations cannot both use the same headroom. Unpaid invoices are not counted because there are no invoices.
7. **Reservation:** optional per order (`reserve_stock`). Confirming reserves each line through the existing reservation rules
   ([0025](0025-stock-reservations.md)) and refuses (409) if stock is not available. A delivery releases the line's own reservation,
   issues, then reserves what is still undelivered. Cancelling releases them.
8. **Delivery (goods issue):** a posted, immutable document against a confirmed or partly delivered order. It posts one negative
   `issue` movement per line through `atlas_inventory::post` in the same transaction and refuses (409) when stock is short or
   when what remains would not cover another purpose's active reservation. Partial deliveries are normal; a line cannot be
   over-delivered (database CHECK).
9. **Delivery reversal:** a separate immutable record with a reason, once per delivery, posting positive `reversal` movements and
   re-opening the order quantities. It needs its own permission (`delivery.reverse`). Reservations released by the delivery are
   not restored; a person reserves again if needed.
10. **Segregation of duties:** none for creating and confirming an order (the foundation keeps it simple); only delivery reversal
    and the credit override need separate permissions. A threshold-based rule needs a decision from the business.
11. **Numbering:** simple per-company sequences, `QT-000001`, `SO-000001`, `DL-000001`. Not a statutory invoice or delivery-note
    numbering scheme.
12. **Not in this slice, each needing a named reviewer:** billing and the receivable invoice, general-ledger posting of revenue and
    cost of goods, returns and credit notes, customer payments and receivables ageing, price lists and discounts, tax, e-invoicing,
    shipping carriers and incoterms, backorders beyond partial delivery, batch and serial tracking, customer custom fields
    ([0014](0014-extensibility.md) covers suppliers and products only), and idempotency keys on deliveries (goods receipts have them).

## Decision

New crate `crates/domains/sales` (quotations, sales orders, deliveries), customers in `master-data` (code, name, contact, payment
terms in days, optional credit limit, active), migration `0035`, permissions `customer.*`, `quotation.*`, `sales_order.*` (including
`confirm` and `credit_override`) and `delivery.*` (including `reverse`), a `sales_clerk` standard role, and a `sales` module (requires
`inventory`) in the module registry. Atlas stays append-only for stock: deliveries and reversals are movements, never edits.

## Consequences

Sales can sell and ship from stock but cannot yet invoice or post to the ledger, so the Finance module sees nothing from it. Those
follow-ups, and every item in answer 12, need review before they are built.
