# 0001 — Tenant isolation: query scoping plus Postgres RLS

Status: accepted (2026-12-06) · Blueprint: §7, §11

## Decision
Tenant-owned tables carry `tenant_id` and have row-level security (RLS) policies keyed on `app.tenant_id`. Every tenant-scoped request runs in a transaction opened by `begin_tenant`, which does `SET LOCAL ROLE atlas_app` and sets `app.tenant_id` with `set_config(..., true)`.

## Why
- RLS is skipped for table owners and superusers. The app connects as the owner, so it drops to the non-owner `atlas_app` role per transaction; otherwise the isolation test would pass while RLS did nothing.
- `SET LOCAL` ends with the transaction, so one request's tenant cannot leak into the next on a pooled connection.
- An unset tenant matches no rows (fail closed).
- Composite unique `(tenant_id, id)` on parents lets child tables use composite FKs, so a row cannot reference another tenant's parent (§7 invariant 6). RLS alone does not stop that.

## Trade-offs
Every tenant-scoped request needs a transaction. Tenants are created by an owner/admin connection, not the app role.
