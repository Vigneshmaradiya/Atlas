# 0003 — Audit log retention

Status: open (needs a business/legal decision) · Blueprint: §11 ("data retention policies" is a later capability)

## Today
`audit_logs` is append-only (trigger blocks UPDATE/DELETE for every role) and grows forever. Writes are audited in the same transaction as the change; permission denials on writes are audited in their own transaction; reads, validation failures and internal errors are not (internal errors are logged with the request id).

## Proposal (not implemented)
Partition `audit_logs` by month on `created_at`. Retention then means detaching and archiving old partitions, never deleting rows, so the append-only guarantee holds.

## Needs from the owner
How long entries must be kept (this depends on the customers' accounting/tax rules; the blueprint says not to claim compliance without expert review) and where archives go.
