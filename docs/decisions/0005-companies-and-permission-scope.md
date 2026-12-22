# 0005: Several companies per tenant; permission scope seam

Status: accepted (resolves the two open decisions of the first architecture review)

## Decision 1: a tenant can own several companies (legal entities)

- Documents and the stock ledger belong to a company. `goods_receipts`, `stock_movements` and `stock_balances` carry
  `company_id`, tied to the warehouse by a composite foreign key `(tenant_id, company_id, warehouse_id)`, so the two
  cannot disagree. Purchase orders already had it.
- Numbering is per company: each company has its own `PO-000001` and `GR-000001`
  (`document_sequences` is keyed `(tenant_id, company_id, doc_type)`; numbers are unique per company, not per
  tenant). The same number can therefore appear in two companies of one tenant; screens show the company next to it.
- Stock is per company because a warehouse belongs to exactly one company. Moving stock between companies
  (inter-company transfer) is not built and would need its own documents.
- Migration 0014 backfills existing rows from the order's or warehouse's company and rebuilds the number counters
  from the documents that exist, so no number is reissued. Verified on a database that already had orders, receipts
  and ledger rows.
- Warehouse codes stay unique per tenant, not per company.
- Not built: reporting that consolidates companies, per-company currency, per-company tax settings.

## Decision 2: permissions take a scope argument; grants stay tenant-wide

- `AuthUser::require(permission, Scope)` and `authorize(..., permission, Scope, action)`. `Scope` is `Tenant` or
  `Company(id)`. All 26 call sites pass `Scope::Tenant` today.
- `AuthUser::allows` is the one place that decides. Grants are tenant-wide, so holding a permission covers every
  scope. Adding company- or warehouse-scoped grants means loading grants with their scope and changing `allows`
  only; handlers do not change.
- To use `Company(id)` for real, a handler must know the company before checking, which for existing orders means
  loading the order first, then checking, inside the same transaction. That pattern is not in use yet.
- Not built: scoped role assignments in the database (`user_roles` has no scope), amount limits.
