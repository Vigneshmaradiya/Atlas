# 0035: Controlling (CO) domain review

Status: **accepted for the foundation slice by the product owner's instruction (2026-12-09 goal: SAP-replaceable ERP); no
controlling/cost-accounting expert has reviewed it; no compliance claim.** The domain-review gate in
[0020](0020-sap-style-module-map.md) was waived for the foundation slice only. Everything outside the slice (allocation cycles,
internal orders, profit centres, product costing, multi-year budget planning) still needs a named reviewer.

## Why Controlling needs a review

Controlling reports where money was spent inside a company. The rules (what a cost centre is, who may post to it, how costs are
rolled up and compared with plans) differ by industry and by an organisation's own policy. This ADR picks neutral defaults to
unblock the foundation and lists what a qualified person must decide.

## Answers for the foundation slice (jurisdiction-neutral defaults)

These are defaults, not advice. They are not reviewed.

1. **Cost centre:** per company; code (unique per company), name, optional parent in the same company, active flag, optional
   responsible user. Code and company never change. A parent chain must not loop (refused in the API and by a database
   trigger). Deactivating is allowed; an inactive cost centre takes no new postings.
2. **Dimension on journal lines:** an optional `cost_centre_id` on `journal_lines`, set when the draft is written. Posted lines
   stay immutable (no UPDATE/DELETE, as in [0024](0024-finance-domain-review.md)); correct by reversal, which copies the cost
   centre. Existing posted entries are untouched (the column is NULL for them).
3. **Required cost centre:** an account flag `requires_cost_centre`, allowed on expense accounts only. A line on such an account
   needs a cost centre (checked in the API and again by the `jl_guard` trigger). Caveat: accounts-payable posting
   ([0031](0031-accounts-payable.md)) writes lines without a cost centre, so it is refused for a flagged expense account until
   AP lines can carry one. Leave the flag off the AP expense account for now.
4. **Cost-centre report:** actuals from posted lines only, per cost centre, account and currency, over an entry-date range, with a
   per-cost-centre roll-up that adds descendants. Lines with no cost centre are not in this report (the trial balance has them).
   Currencies are never mixed.
5. **Budgets:** one budget per company, cost centre, fiscal year and currency, with an annual amount per account (a header account
   acts as an account group and covers its descendants). Budgets are **versioned and append-only**: a change is a new version; the
   highest version is current. Fiscal year means the calendar year in this slice (no fiscal-year table). Budgets do not roll up
   the cost-centre tree; each cost centre is budgeted on its own.
6. **Variance report:** for the current version, per budget line: budget, actual (the cost centre's own posted lines, debits minus
   credits, in the budget's currency, for the account and its descendants) and variance = budget minus actual.
7. **Permissions:** `cost_centre.read/write`, `budget.read/write`; the accountant role gets both writes, every role with `@read` the
   reads. The module `controlling` requires `finance`.

## Where it lives

A new crate `atlas-controlling` owns cost centres, the report and budgets. It has no dependency on `atlas-finance`: it reads
finance tables (`journal_lines`, `accounts`) by SQL, the same way finance reads inventory numbering. Finance itself carries the two
small pieces that belong to the ledger: the `cost_centre_id` column with the `requires_cost_centre` flag, and the check at entry
time. Putting everything into finance would have grown an already large crate with a second bounded context.

## Not in this slice (follow-ups)

- Allocation cycles (assessment/distribution between cost centres), statistical key figures.
- Internal orders, profit centres, activity types and rates.
- Cost centre on AP documents and purchase order lines; defaulting a cost centre per user or per account.
- Budget approval workflow, budget upload, multi-year or period-level phasing, a real fiscal-year table.
- Cost centre validity dates and re-parenting history.
