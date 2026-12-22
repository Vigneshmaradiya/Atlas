# 0019: Workflow engine (configurable approvals as data)

Status: accepted. Generalises the earlier purchase order approval policy and the two-step requisition rule (both folded in at the end of this file). Implements product-plan item E1; E2 (rules and notifications) is left as a follow-up below.

## Decision

- **Definitions are data.** A tenant has, per document type, versions of a workflow: `workflow_definitions` (one row per
  version) and `workflow_steps`. Document types: `purchase_order`, `requisition`, `supplier_invoice`, `sales_order`,
  `customer_invoice`, `journal_entry`. At most one version per type is `active` (partial unique index). Publishing a new
  version retires the previous one; nothing is edited in place (the steps table is insert-only for the app role).
- **Steps.** Ordered. Each has an optional condition (`amount >= X` in a currency; optional company; optional warehouse), an
  approver (a role or one named user) and a mode (`any` holder of the role, or `all` holders). Step 1 must be unconditional so
  that a document always has at least one step. Steps run in order; a step whose condition does not match the document is skipped.
- **Rules that are always on.** The creator never decides on their own document (segregation of duties), and one person
  decides at most one step of an instance. In `all` mode the creator is left out of the set that must decide, so a step cannot
  be stranded by them. These are not options.
- **Fail closed.** If the document's amount, currency, company or warehouse is unknown, or in another currency than the
  condition's, the condition counts as met (the step applies). Silence never lets a document skip an approval. A requisition has
  no currency, so its estimate is read as being in the condition's currency (as in the legacy requisition rule).
- **Instances and history.** `workflow_instances` binds one document to the definition version current when its first decision
  is made, and snapshots the amount, currency and company/warehouse used for conditions. Publishing a newer version never changes
  a running instance. `workflow_decisions` is the insert-only history (who, step, approved/rejected, comment, when); each insert
  writes an audit entry in the same transaction. An edit that voids approvals (a purchase order edited after send-back) marks the
  instance `voided`; the decisions stay as history and the next decision starts a new instance on the then-active version.
- **Enforcement stays in Rust and only when a workflow is active.** `purchase_order` approve and `requisition` approve call the
  engine instead of their legacy step logic; `supplier_invoice` post additionally requires an approved instance. With no active
  workflow for the type the old code path runs unchanged (the legacy approval tables and tests untouched). `sales_order`, `customer_invoice`
  and `journal_entry` definitions can be stored, activated and dry-run now, but their endpoints do not call the engine yet.
- **Inbox.** The purchase order inbox asks the engine who may decide the next step when a workflow is active. The legacy tables
  keep their old data readable; new documents under an active workflow write only to the engine tables.
- **API** (`apps/api/src/workflows.rs`): `GET /workflows` (active + versions per type), `PUT /workflows/{doc_type}` (publish
  new version), `DELETE /workflows/{doc_type}/active` (back to legacy behaviour), `POST /workflows/{doc_type}/explain`
  (dry-run: which steps and approvers a document of this amount would need), `GET /workflows/{doc_type}/{id}/timeline`,
  `POST /workflows/{doc_type}/{id}/decide` (approve or reject with a comment). Permissions `workflow.read`, `workflow.write`
  (seeded to admin only; `workflow.read` also reaches everyone with `@read`).

## Not in this version

- Product-group conditions: Atlas has no product group or category model yet.
- Enforcement for sales orders, customer invoices and journal entries; delegation, escalation, deadlines, reassignment.
- **E2, rules and notifications** (when X then notify or create a task): deliberately skipped; the history table and audit
  entries are the hook a later rules engine would read.
- Rejecting a purchase order through the engine (orders are sent back, which already voids approvals).

## Folded in from removed ADR 0017 (purchase-order approvals) and 0027 (requisition steps)

The legacy path that runs when no workflow is active keeps these rules: an order stays `draft` until its last step is decided
(`approved_by`/`approved_at` mean the final approver); with no policy rows the default is one step, anyone holding
`purchase_order.approve` except the creator; a step applies when the total including tax is at or above its `min_amount`, and an
order in another currency than the policy's fails closed (every step applies); one person decides at most one step per order
(unique per tenant, order, decider); any edit of a draft clears its decisions in the same transaction. A role used by a policy
cannot be deleted or lose `purchase_order.approve`. **Send back with a reason** (1 to 500 characters, by anyone who may decide the
next step) clears decisions, appends to the insert-only `purchase_order_returns` and audits `purchase_order.sent_back`; the order
waits for its creator until it is edited. Requisitions use a two-step rule above an amount threshold, with distinct approvers.
