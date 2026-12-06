# 0004: Purchase order rules (segregation of duties, tax, units)

Status: accepted

## Decisions

1. **Segregation of duties.** The creator of a purchase order cannot approve it. Enforced twice: in Rust
   (a 409 with a clear message) and by a `CHECK (approved_by <> created_by)` so a bypass of the app still fails.
   The constraint is `NOT VALID`, so orders approved before it existed (dev data only) are not rewritten.
   Needs a second approver in every tenant; a one-person tenant cannot approve. Revisit if that matters
   (a per-tenant "allow self approval" setting would be the way, not removing the rule).
2. **Tax is per line**, a percent (0-100, 2 decimals). `tax_amount = round(line_total * rate / 100, 2)`, computed by the
   database as a generated column from the same inputs as `line_total`. Totals are `subtotal`, `tax_total`, `total`.
   No tax codes, jurisdictions or tax-inclusive prices yet.
3. **Units.** A line may be ordered in another unit than the product's if a direct `unit_conversions` row
   exists (`1 from = factor to`). No chaining, no automatic reverse. The factor is copied onto the line, so
   changing a conversion later never rewrites existing orders. Stock, receipts and the over-receipt guard
   count in the product's unit (`base_quantity`, `received_quantity <= base_quantity`).
4. **Listing** is paged (`limit` 1-200, default 25) with search on number or supplier name and a status filter.
   Search is a simple `ILIKE` with escaped wildcards; move to full-text or trigram indexes when volume needs it.

## Consequences

Goods receipt (next step) must add to `received_quantity` in base units. Conversions are append-only for now
(no edit/delete), which keeps the audit trail simple.
