# 0017: Configurable approval workflow and "My inbox"

Status: accepted (design reviewed with the advisor). This is step 2 of ADR 0014.

## Goal

Today a purchase order has one approval: anyone with `purchase_order.approve` other than the creator. Organisations need
larger orders to pass more people, and approvers need one place to see what waits for them. The policy is data a tenant
configures; the rules are evaluated in Rust.

## Decisions

1. **No new status.** An order stays `draft` while steps are pending and becomes `approved` when its last required step is
   decided. `approved_by` and `approved_at` mean the final approver, so `po_approver_not_creator` and everything that reads
   those columns stay valid, and the creator still does not click a separate "submit".
2. **No policy rows means the default policy.** One implicit step: anyone holding `purchase_order.approve` except the creator.
   That is today's behaviour exactly. New tenants need no seeding (same pattern as `tenant_modules`).
3. **Policy.** One `approval_policies` row per tenant and document kind, with a currency, and ordered
   `approval_policy_steps`: `step_no`, `min_amount` (NUMERIC, compared in Postgres or `rust_decimal`, never in JS) and an
   optional approver role (composite `(tenant_id, role_id)` FK; none means any holder of the permission).
   - A step applies when the order's total including tax is at or above its `min_amount`. Steps are decided in `step_no`
     order. Step 1 has `min_amount` 0, amounts never decrease, numbers are 1..n, so at least one step always applies.
   - An order in another currency than the policy's **fails closed**: every step applies.
   - Saving a policy replaces all its steps at once, and every step role must grant `purchase_order.approve`.
4. **Decisions** are rows in `purchase_order_approvals`. `UNIQUE (tenant_id, purchase_order_id, step_no)` means two concurrent
   approvers cannot both satisfy a step. `UNIQUE (tenant_id, purchase_order_id, decided_by)` makes the database enforce that
   one person decides at most one step of an order. The order row is locked first, as `approve` already does.
5. **Any edit to a draft clears its decisions**, in the same transaction, with an audit entry. Otherwise someone could
   approve a small order and have it raised afterwards.
6. **A policy changed mid-approval:** required steps are re-evaluated at every decision against the current policy and total.
   A recorded decision counts only for a step that still exists.
7. **One eligibility rule** serves both the inbox and the approve call: the caller holds `purchase_order.approve`, holds the
   step's role if it has one, is not the creator and has not decided another step of this order. An ineligible caller gets
   409, the same status as today's segregation-of-duties refusal. The inbox is that rule applied to the draft orders.
8. **Roles used by a policy are protected:** a role a step uses cannot be deleted (409), and `purchase_order.approve` cannot
   be removed from it, otherwise a policy could be left with nobody able to approve.
9. **A policy change can leave no step pending** (the decisions already recorded cover what is now required). The order stays a
   draft until the next eligible approver, who is not the creator, signs it off; no new decision row is written.
10. **Rejecting an order** is still not built. Sending back (amendment below) covers the real need.

## Surface

- `GET /approvals/inbox`: draft orders the caller can decide now, with the step they would decide.
- `GET /purchase-orders/{id}/approval`: progress (steps, who decided, when) and whether the caller can act now, so the
  order page does not rebuild the rule in TypeScript.
- `GET /approval-policy` (needs `purchase_order.read`) and `PUT /approval-policy` (needs `approval_policy.write`).
- `approval_policy` is a permission prefix of the procurement module, so it disappears when procurement is switched off.
- Every decision and every policy change is audited.

## Not built

Rejection (as a final state), delegation and substitutes, parallel approvers per step, approval for other documents (the
`entity` column allows it later), notifications.

## Amendment: send back with a reason

The standard `approver` role holds `purchase_order.approve` but not `purchase_order.write`, so an approver who disagrees with
an order could neither cancel it nor tell anyone why. It stayed in their inbox and the creator heard nothing.

1. **Who and when:** whoever may decide the next step (the same `Eval::check` as approving: not the creator, has not decided
   another step, holds the step's role) may send a draft back. Needs `purchase_order.approve`. A non-draft order cannot be sent back.
2. **A reason is required**, 1 to 500 characters after trimming.
3. **Effects, in one transaction with the order row locked:** every recorded decision is cleared, one row is appended to
   `purchase_order_returns` (order, who, reason, when; select and insert only, never updated or deleted), and
   `purchase_order.sent_back` is audited. The order stays a draft; no new status.
4. **Sent back means waiting for the creator:** while the latest return is newer than the order's `updated_at`, the order is in
   nobody's inbox and `approve` is refused ("sent back, needs changes"). Any edit of the draft sets `updated_at` past the return,
   which puts it back in the approvers' inboxes at step 1. The reason stays in `purchase_order_returns` as history.
5. **Surface:** `POST /purchase-orders/{id}/send-back` with `{ reason }` returns the order; `GET /purchase-orders/{id}/approval`
   gains `sent_back` (who, reason, when) while the order is waiting for changes, so the page shows it to everyone who opens the draft.
6. **Not built:** a reply from the creator, notifications, and rejection as a final state.
