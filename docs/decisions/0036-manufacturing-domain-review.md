# 0036: Manufacturing (PP) domain review

Status: **accepted for the foundation slice by the product owner's instruction (2026-12-10 goal: SAP-replaceable ERP); no
manufacturing/production expert has reviewed it; no compliance claim.** The domain-review gate in
[0020](0020-sap-style-module-map.md) was waived for the foundation slice only. Everything outside the slice (routings, work
centres, capacity planning, MRP, co-products, costing, quality) still needs a named reviewer.

## Why Manufacturing needs a review

Production turns components into a finished product. How scrap is counted, when components are consumed, whether you may
over-produce and how a made batch is costed differ by industry and by company policy. This ADR picks neutral defaults to
unblock the foundation and lists what a qualified person must decide.

## Answers for the foundation slice (neutral defaults)

These are defaults, not advice. They are not reviewed.

1. **Bill of materials (BOM):** one header per finished product and version. A line names a component product, a quantity per
   **one** unit of the finished product and a scrap percentage (0 to under 100). The line unit is the component product's own
   unit (no unit conversion in this slice). A BOM is immutable: a change is a new version; the highest version is current.
   A product may not be its own component and a component appears once per BOM. Multi-level BOMs are plain data (a component
   may itself have a BOM) but nothing explodes them, so no cycle check is needed yet.
2. **Required quantity** of a component for `n` finished units is `round(n x quantity per x (1 + scrap/100), 4)`, rounded half
   away from zero. For partial completions the consumed total is computed from the **cumulative** produced quantity, so the sum
   of the parts equals the whole and rounding never drifts.
3. **Production order:** per company (taken from the warehouse), numbered `PRD-nnnnnn` with `next_number`. Status
   `draft -> released -> in_progress -> completed`, and `draft|released -> cancelled`. The BOM version and its components are
   copied onto the order at creation, so a later BOM version does not change an open order. One warehouse supplies components;
   the finished product is received at a warehouse chosen at each completion (same company).
4. **Release** reserves every component in the order's warehouse through the inventory reservations
   ([0025](0025-stock-reservations.md)). If any component is not available the release is refused (409) and nothing is
   reserved (one transaction).
5. **Complete** (backflush, `production_order.complete`): for a produced quantity of at most the open quantity, in ONE
   transaction: the order's reservations are closed, components are issued (negative `issue` movements; stock cannot go
   negative), `ensure_covered` confirms other reservations still hold, the finished product is received (positive `receipt`
   movement), a completion record with its lines is written, and the components of the unproduced rest are reserved again. No
   over-production. The order becomes `in_progress`, or `completed` when the full quantity is made.
6. **Reversal** of a completion writes opposite `reversal` movements for exactly the recorded lines; nothing is deleted. It is
   refused (409) when the finished product is no longer in stock. A completion can be reversed once. The order falls back to
   `in_progress` (or `released` when nothing is left made) and the remaining components are reserved again.
7. **Shortage report:** for open orders (draft, released, in progress) and each component: remaining requirement, on hand,
   what is free for this order (on hand minus other reservations) and the shortage. Each order is judged alone: two orders
   competing for the same stock are not netted against each other.
8. **Permissions:** `bom.read/write`, `production_order.read/write/release/complete`. New standard role `production_planner`
   (all reads plus these writes); admin has everything, every role with `@read` the reads. The module `manufacturing`
   requires `inventory`.

## Where it lives

A new crate `atlas-manufacturing` depends on `atlas-inventory` (stock ledger `post`, `next_number`, reservations). It does not
touch finance, so no journal entry is written: valuation of consumed material and made goods is out of scope.

## Not in this slice (follow-ups)

- Routings, work centres, operations, capacity, scheduling; MRP and planned orders.
- Co-/by-products, phantom and alternative BOMs, effectivity dates, unit conversion, over-delivery tolerance.
- Costing and the accounting entries (WIP, variances); production scrap booked as a movement; batch/serial tracking.
- Manual component picking before completion, reservations per lot, quality inspection.
