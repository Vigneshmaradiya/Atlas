# 0039: Notifications centre, global search and the Home workspace

Status: accepted (foundation slice, no expert review). Migration `0043_notifications.sql`; crates `atlas-notifications`
and `atlas-search`; API `apps/api/src/notifications.rs` and `apps/api/src/workspace.rs`. Plan packages B5, B3 and B2
([product plan](../strategy/product-plan.md)).

## Why

People had to open each list to learn that something waited for them, and finding a document meant knowing which menu it
lived under. The Home page asked for about twenty counts one request at a time.

## Decisions

1. **A `notifications` table, one row per recipient** (`kind`, `title`, `body`, in-app `link`, `source_type`/`source_id`,
   `read_at`). Tenant RLS and a composite `(tenant_id, user_id)` foreign key as everywhere. The app role may insert and
   may update only `read_at`; nothing is deleted.
2. **Written by explicit calls, in the transaction of the event.** Domain code calls `atlas_notifications::notify` or
   `notify_holders` right after the audit entry of the change, so the notification commits or rolls back with it. There are
   no database triggers or listeners. The events covered:
   - a purchase order created, or edited after being sent back, tells the people who may decide its next step. The
     recipient list uses the same rule as the approvals inbox (`evaluate` and `Eval::check`), so the two cannot disagree;
     after a non-final approval the holders of the next step's role are told;
   - a purchase order approved or sent back tells its creator;
   - a requisition submitted tells the holders of `requisition.approve` (not the creator); approved or rejected tells the
     creator;
   - stock at or below its reorder level tells the holders of `reorder_level.write`. It rides on `stock_alerts`, which
     already opens one alert per crossing, so it is once per crossing by construction. It is written by the worker's
     recheck, in the same transaction that opens the alert;
   - a production order created with components that stock does not cover tells its creator. Releasing an order that is
     short refuses and rolls back, so a shortage can only be reported while the order is a draft.
3. **Overdue and due-soon supplier invoices have no triggering event.** Nothing happens when a day passes, so this one
   is not "in the same transaction as the event". The worker runs `atlas_finance::ap::notify_due(today)` about once an
   hour for every organisation, in that organisation's own tenant transaction, telling the holders of `payment.write`
   about posted invoices with an open balance due within 3 days or past due. A `dedupe_key` (unique per user) makes a rerun
   write nothing; "due soon" and "overdue" are separate keys, so an invoice is told twice at most. To list the
   organisations the worker role gets `SELECT (id)` on `tenants` through a policy limited to that role. Without the worker
   running, these two kinds do not appear.
4. **Self-scoped in Rust, not in RLS, and no new permission.** Every list, count and update function takes the caller's
   `user_id`; marking someone else's notification read is a 404, so ids cannot be probed. RLS still isolates tenants.
5. **Reading is not audited.** Read marks are per-user interface state, not business data. The business event behind a
   notification already has its audit entry.
6. **Email is a follow-up.** This slice only fills the in-app centre. A digest (plan B5) needs an outbound-mail
   decision and a per-user preference and is left for later.
7. **Global search** is `GET /search?q=` (2 to 80 characters; `%`, `_` and `\` are escaped through the shared
   `like_pattern`). It searches suppliers, customers, products, purchase orders, requisitions, sales orders, quotations,
   deliveries, supplier invoices, journals and production orders by number, code, SKU or name, at most five per kind. A kind
   is queried only when the caller holds the read permission its list already needs (`finance.read` for invoices and
   journals); other kinds are never queried. Plain `ILIKE` with no index: fine for the demo scale, to be revisited with a
   trigram index when the load tests (plan E8) say so. The command palette also offers "New ..." actions, filtered by
   write permission.
8. **Home is composed from one summary call.** `GET /home/summary` returns every count the page needs; a count is `null`
   when the caller lacks the permission behind it. Together with the chart queries and the recent notifications this keeps
   Home to about eight requests, all given a `staleTime`. The Apps launchpad is derived from the navigation manifests
   (no manifest change); "most used module" is a counter in the browser's `localStorage` (`atlas.nav.usage`), used only to
   choose which sidebar section opens by default.

## Not done

Email digests; per-user notification preferences; tasks that are not documents; push to mobile; retention of old
notifications; a full-text index for search; a customer page to link to (a customer hit opens the customer list).
