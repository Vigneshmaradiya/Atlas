# 0038: Document dates, and an expected date before the order date is a 422

Status: accepted. Builds on ADR 0003 (purchase order rules), 0004 (goods receipts) and 0018 (stock valuation and posting).

## Context

Purchase orders, goods receipts, sales orders and deliveries were always dated "now". A history cannot be entered or imported through
the API, and a demo or a migrated business showed every document on one day. Separately, a purchase order created with an expected
delivery date before its order date (that is, in the past) broke the table's `CHECK (expected_date >= order_date)` and answered
HTTP 500 instead of a validation error.

## Decision

1. **Expected date.** `expected_date` before the order date is a 422 naming the order date, on create and on editing a draft. "Today" is
   the database's `current_date`, the clock of the column default. The table CHECK stays as the last line of defence. Converting a
   requisition uses its "needed by" only as a default: if that day has passed the purchase order gets no expected date (an explicit
   past date is still a 422).
2. **Optional document dates, all defaulting to today and never in the future (422):**
   `order_date` on a purchase order (create; an edit of a draft keeps the stored date unless it names another) and on a sales order
   (create); `received_on` on a goods receipt; `delivered_on` on a delivery. A receipt or delivery cannot be dated before its order.
3. **What a date moves.** The stock movements of the receipt or delivery are stamped noon UTC of that day (so the calendar day is the same
   in every zone from UTC-11 to UTC+11), `goods_receipts.received_at` and `deliveries.delivered_at` likewise, and the journal entry the
   posting rules make is dated the day the stock moved (`stock_posting::post_event` reads it from the movements). A reversal is
   stamped and dated today. The entry's fiscal period must be open (409 otherwise, and nothing is written). Valuation stays the moving
   average of the moment the document is booked: send documents in date order and the book matches the calendar.
4. **Not dated:** approvals, confirmations, transfers, stock counts and production completions still happen "now"; their own timestamps
   are not back-dated.

## Cost and what is not done

Back-dating is a power, but it adds no new permission: whoever may receive goods may date the receipt, as they could already date invoices
and payments. It is audited like any receipt. Not done: a setting to forbid back-dating, dating of approvals, or back-dating into a
closed period (refused by the period check).
