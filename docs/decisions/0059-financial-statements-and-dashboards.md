# 0059: Financial statements and the administrator's control tower

Status: accepted, by the product owner's instruction (`docs/strategy/reporting-and-dashboards-plan.md`, R1b and R2a). **No compliance
claim for any country or standard.** No accountant has reviewed the statement layout.

## Context

Atlas had a trial balance, aging and a tax summary, but no profit and loss, no balance sheet and no administrator overview.

## Decision

1. **What "posted" means.** A statement reads only `journal_entries.status = 'posted'`. A draft entry, and its lines, never appear in
   any figure. Reversals are ordinary posted entries, so a reversed entry nets to zero.
2. **Base currency only.** Figures are the sum of posted lines of entries whose currency equals the company's base currency
   (ADR 0057: documents post in base; manual entries may carry another currency without conversion). Posted entries in another
   currency are left out and counted in `excluded_entries`; the screen says so. There is no translation.
3. **Signs.** Income, liabilities and equity are shown as credits less debits, assets and expenses as debits less credits, so a
   normal balance is positive and an abnormal one is in parentheses. Amounts are `NUMERIC` in SQL and `rust_decimal` in Rust, and
   travel as decimal strings. Group subtotals on screen are added as integers of 1/10000, never floats.
4. **Profit and loss** (`GET /profit-loss`): for `from..to` and an optional comparison range, revenue (income accounts), expenses
   (expense accounts) and the net result. No gross margin: the chart has no report groups, and guessing from account codes would be
   wrong for most charts.
5. **Balance sheet** (`GET /balance-sheet`): every posted entry dated on or before `as_of`, and optionally a second date. Equity
   includes `result_to_date` (income less expenses of all posted entries up to the date), because Atlas has no year-end close yet and
   so no retained-earnings transfer. The check line is assets less (liabilities plus equity), computed from the account balances;
   it is zero because each posted entry balances, and shows as an error if it ever is not.
6. **Drill-down** (`GET /account-lines`): the posted base-currency lines of one account with the opening balance and a running
   balance, at most 2000 lines (flagged `truncated`). Every statement line links to it with the account and dates.
7. **Permission.** The trial balance's: `finance.read`. Tenant isolation is row-level security through `begin_tenant`.
8. **Presentation.** Each statement shows company, currency, period, the basis ("posted entries") and a generated-at time. An empty
   period says "No posted entries in this period" and links to Journal entries. CSV export is client-side from the loaded figures.
9. **Control tower (R2a).** Specified with the dashboard change (same ADR, amended there).

## Consequences

Accuracy rests on the ledger's own rules (balanced entries, append-only). Not built: cash flow, budget column, cost-centre filter,
PDF export, multi-currency translation, comparative columns by month.
