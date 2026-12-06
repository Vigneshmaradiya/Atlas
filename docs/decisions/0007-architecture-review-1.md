# 0007: Architecture review after Phase 2 (procurement to stock)

Status: accepted; the two open decisions are resolved in ADR 0008

One design review (the egm design critic, 8 findings), checked against the code before acting.

| # | Finding | Outcome |
|---|---------|---------|
| 1 | Permissions are flat strings with no scope (company/warehouse/amount) | OPEN, see below |
| 2 | No legal-entity level | Half true. Orders carry `company_id`, enforced against the warehouse. Receipts, the ledger and document numbers are tenant-wide. OPEN, see below |
| 3 | Outbox cannot be drained (INSERT-only grant, RLS hides rows from a cross-tenant worker) | Built in ADR 0011 (worker role, `SKIP LOCKED`, at-least-once, event id, `schema_version`); no process runs it until the first consumer. Originally: before the first consumer: a dedicated worker role, `FOR UPDATE SKIP LOCKED` claiming, at-least-once delivery with the event id as the consumer's dedupe key, a `version` field in the payload |
| 4 | Idempotency keys never expire | Done (migration 0013): `expires_at` (7 days), expired keys are forgotten on claim, `purge_expired` for a periodic job. The request body is still stored and compared as JSON (bounded to 200 lines, no extra dependency). Revisit a hash if bodies grow |
| 5 | Procurement hand-orchestrates the stock posting | Accepted as is: inventory stays a leaf. Add a `source_type` registry only when a second stock source (sales, transfers) exists |
| 6 | Cross-domain foreign keys | Intentional: one database, composite tenant keys, no shared tables between modules. Splitting a module out later means replacing FKs with events; accepted |
| 7 | Hot balance row; no valuation | Hot row accepted (a posting touches one row; receipts of one product and warehouse serialise, which is correct). `unit_cost` on movements is NOT added yet: costing method (average, FIFO) is undecided, and a wrong guess is worse than a later migration. A production reconciliation query (ledger vs balances) is still to write |
| 8 | Audit, ledger and outbox grow forever; partition early | Deferred until retention (ADR 0003) is decided. Partitioning needs the partition key in every unique key, so decide it together with retention |

## OPEN decisions (need the product owner)

1. **One tenant = one legal entity, or many?** If many, receipts/ledger/numbering need `company_id` and
   per-company number sequences. Cheapest now, hardest later.
2. **Permission scope.** Tenant-wide grants only, or `(permission, company or warehouse scope)`? If scoped,
   `require()` takes a scope argument and every handler changes.
