# 0061: Cash flow statement and budget vs actual

Status: accepted, by the product owner's instruction (`docs/strategy/reporting-and-dashboards-plan.md`, R1c). **No compliance claim
for any country or standard.** No accountant has reviewed the layout. Extends ADR 0059 (statements) and ADR 0035 (controlling).

## Decision

### Cash flow (`GET /cash-flow`, `finance.read`)

1. **Cash** is the bank account chosen in Finance settings (`finance_account_settings.bank_account_id`) and every account below it.
   Atlas has no account flag for cash, and a guess from account codes would be wrong for most charts. With no bank account chosen
   the endpoint answers 422 naming Finance settings, and the screen links there.
2. **Indirect method, from posted base-currency entries** (the rules of ADR 0059: drafts never count, other-currency entries are
   counted in `excluded_entries` and left out). Starting from the net result of the period (income less expenses), each other
   balance-sheet account contributes its **effect on cash**, which is minus its movement of debits less credits in the period: a
   rise in receivables or stock is negative, a rise in payables is positive.
3. **Sections.** *Operating* = net result + change in non-cash assets + change in liabilities. *Financing* = change in equity
   accounts (capital, drawings). There is **no investing section**: the chart has no asset classes, so fixed assets cannot be told
   from working capital without guessing; they currently fall under "change in assets" in Operating. The screen says so.
4. **Check line.** Opening cash (cash balance up to the day before `from`) plus the net movement must equal the closing cash
   (cash balance up to `to`), the two read from the ledger separately from the movement. It is zero because every posted entry
   balances; it shows as an error if it ever is not.
5. **Comparison** period as for Profit and loss (same length before, or a year earlier), a Change column, CSV export, and every
   account line drills to `GET /account-lines`.

### Budget vs actual (`GET /budget-variance`, `budget.read`; the existing endpoint, extended)

1. **Period.** New optional `from` and `to`, both inside `fiscal_year` (the calendar year, as budgets are). Left out they mean the
   whole year, so the previous behaviour is unchanged.
2. **Period budget = annual amount x months / 12.** Each calendar month counts a twelfth; a part month counts by days covered over
   days in the month. Full year gives the annual amount exactly; one month gives a twelfth. Rounded half away from zero to 4
   places (the budget's precision). There is no monthly phasing (seasonality) yet. `annual_budget` is returned beside `budget`.
3. **Variance** stays *period budget minus actual* (negative = overspent), `variance_pct` = variance / period budget x 100,
   2 places, none when the budget is 0.
4. **Colour, the inverse-trend convention.** Budgets here are of costs, so a lower number is the good direction: over budget
   (negative variance) is red and labelled "Over", under budget is green and labelled "Under". The word is always shown, never
   colour alone.
5. **Drill-down.** `GET /account-lines` gets an optional `cost_centre_id` and now includes the account's sub-accounts (as the
   variance's actual does for a header account), so the lines behind the actual are exactly the ones counted. Like every
   statement, it reads base-currency entries; an actual in a budget currency other than the base is therefore not drillable.

## Consequences

No migration. `VarianceRow` gains `annual_budget` and `variance_pct`; `AccountLinesParams` gains an optional field.
Not built: investing section, direct method, monthly budget phasing, income budgets, budgets in other currencies, fiscal years
other than the calendar year, PDF export.
