# 0032: Financial statements and the administrator's control tower

Status: accepted, by the product owner's instruction (`docs/strategy/reporting-and-dashboards-plan.md`, R1b and R2a). **No compliance
claim for any country or standard.** No accountant has reviewed the statement layout.

## Context

Atlas had a trial balance, aging and a tax summary, but no profit and loss, no balance sheet and no administrator overview.

## Decision

1. **What "posted" means.** A statement reads only `journal_entries.status = 'posted'`. A draft entry, and its lines, never appear in
   any figure. Reversals are ordinary posted entries, so a reversed entry nets to zero.
2. **Base currency only.** Figures are the sum of posted lines of entries whose currency equals the company's base currency
   (ADR 0030: documents post in base; manual entries may carry another currency without conversion). Posted entries in another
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

## Control tower (R2a), amended

Route `/control-tower` in Administration, shown to people holding `audit.read` (the administrator role has it). Three read-only
summaries, each also needing the permission of the data it shows, each answering `Cache-Control: private, max-age=60` and cached
for 60 s in the browser:

- `GET /control-tower/money` (+ `finance.read`): revenue, expenses and net result of the last 30 days against the 30 before;
  cash, receivables and payables as balances of the accounts mapped in Finance settings, today against 30 days ago (an unmapped
  account says so and links to Finance settings instead of showing 0); revenue and expenses per month for 12 months; receivable and
  payable aging by days late today (open amount = total less posted allocations, times the document's frozen rate, in base
  currency); top 5 customers and suppliers by posted invoice subtotal over 365 days. Flows and balances read the posted ledger
  exactly as the statements do (rule 1 and 2 above), so the revenue tile equals Profit and loss for the same dates.
- `GET /control-tower/operations` (+ `purchase_order.read`): open purchase orders (draft, approved, partly received) by count and
  value; draft orders and submitted requisitions awaiting a decision by days waiting; stock value per warehouse as quantity times the
  latest known cost (the newest stock-movement cost, else the newest order price in base currency). It is **not** a valuation
  method (no FIFO or average); products with no known cost are left out and counted.
- `GET /control-tower/control` (`audit.read`): ledger-chain status (verified, failed, never verified, last check) and the latest 12
  audit entries as sentences ("Carol posted journal entry JE-1"), sign-ins left out.

Every tile links to the screen that explains it; an empty tile says what to do. Figures over 99,999 are shown compact in en-IN
("8.6Cr", "95L") with the exact grouped value in the aging pills and the screen-reader text. Insights are plain sums; no AI.
Not built: role variants, on-time delivery, unusual-posting rules, failed sign-ins, backups, cash-position line.
Dependency: `chrono` added to the API crate (already in the workspace) for the date windows.

## Folded in from removed ADR 0061 (cash flow and budget vs actual)

`GET /cash-flow` (`finance.read`) is the indirect method on posted base-currency entries: cash is the bank account chosen in Finance
settings plus its sub-accounts (422 naming the settings if none); each other balance-sheet account contributes minus its debit-less-credit
movement; Operating = net result + change in non-cash assets and liabilities, Financing = change in equity, and there is no investing
section (no asset classes). A check line (opening cash + movement = closing cash) must be zero. `GET /budget-variance` takes optional
`from`/`to` inside the fiscal year; period budget = annual x months / 12 (part months by days), variance = period budget minus actual,
shown red "Over" or green "Under" with the word, never colour alone. No compliance claim; no accountant reviewed the layout.
