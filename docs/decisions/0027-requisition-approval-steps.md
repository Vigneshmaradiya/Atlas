# 0027: Requisition approval steps

Status: accepted. Follows [0021](0021-purchase-requisitions.md), which named multi-step approval as a follow-up, and borrows the
ideas of [0017](0017-approval-workflow.md) (threshold, distinct approvers, segregation of duties).

## Decision

- **One threshold, two approvers.** A tenant may set a requisition policy: a currency and an amount. A requisition whose
  estimated amount is at or above it needs two approvals from two different people. Below it, or with no policy, one approval
  is enough, exactly as in 0021. Two steps is the whole feature: no per-step roles, no longer chains.
- **A requisition has no prices**, so the requester gives an `estimated_amount` (0 or more, 2 decimals, in the policy currency).
  While a policy is set, submitting without an estimate is refused (422): silence must not be a way past the threshold. The
  estimate is part of the draft and frozen with it by `pr_content_guard`.
- **The number of approvals is fixed at submit** (`approvals_required`, 1 or 2). Changing or removing the policy later never
  changes a requisition already waiting. The currency is stored on the policy only; it is not compared with the estimate, so
  an estimate is read as being in the policy currency (a known limit; a per-requisition currency can come with budgets).
- **Who may approve.** `requisition.approve` as before. The creator never approves (409), and the same person cannot give both
  approvals (409, and also `UNIQUE (tenant_id, requisition_id, approved_by)` so the database refuses it whatever the code does).
  Approvals are rows in `purchase_requisition_approvals` (insert-only, composite FKs, RLS). The first of two leaves the
  requisition `submitted` and writes `purchase_requisition.approval_given`; the last moves it to `approved`, sets `decided_by`
  to the final approver and writes `purchase_requisition.approved`. The row is locked first (`FOR UPDATE`), so two simultaneous
  approvals queue up.
- **Reject and cancel are unchanged**: any eligible approver can reject at any point; approvals already given stay as history.
- **Why a new table and not `approval_policies`.** That table and its steps are read without an entity filter by the order
  code, and its steps carry order-specific roles (`purchase_order.approve`). Sharing them would mean changing every order query
  to filter by entity, for a policy that is a single number. `requisition_approval_policies` is one row per tenant.
- **API.** `GET /requisition-approval-policy` (`requisition.read`), `PUT` (`approval_policy.write`, reused so existing admins
  keep working; a null `min_amount` restores the default). A requisition now returns `estimated_amount`, `approvals_required`
  and `approvals` (step, who, when).

## Not in this version

Per-step roles, more than two steps, per-requisition currencies, withdrawing an approval, notifying the next approver.
