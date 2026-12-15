# Reporting, financial statements and dashboards: what is missing and what to build

Status: plan, written after the owner found that Atlas has only a trial balance, aging and tax summary, no profit and loss, no
balance sheet and no administrator dashboard. SAP comparison rows are from general product knowledge and are **not verified**
against current SAP documentation; use them as a working list.

## What exists today

- Finance: trial balance, payables and receivables aging, customer statement, tax summary.
- Reports: a generic report builder (dataset, filters, one measure, bar / donut / line) and saved reports.
- Home: per-user dashboard (counts, a stock-movement line, setup progress).
- Administration: Ledger integrity, audit log.

## Gap 1: financial statements (R1)

All derive from posted journal lines in the company's base currency, by account type and report group, for a period range and an
optional comparison period; every number drills down to the journal lines behind it (SAP "line item display").

| Report | Notes |
|---|---|
| Profit and loss (income statement) | Revenue, cost of sales, gross margin, operating expenses, other, net result; period vs prior period vs budget; by month columns; by cost centre filter |
| Balance sheet | Assets, liabilities, equity as of a date; check line (assets = liabilities + equity); comparison column |
| Cash flow statement | Indirect method from the balance sheet movements; direct method later with bank data |
| General ledger / account line items | Every line of one or more accounts with running balance, filters, drill to document |
| Account balances by period | Debit, credit, balance per account per month (matrix) |
| Budget vs actual | Controlling budgets against posted costs, variance and variance % |
| Segment / cost-centre P&L | Same P&L filtered by cost centre tree |
| Foreign-currency views | Document currency vs base; revaluation lines once FX revaluation exists |

Rules: statements read only posted entries; unbalanced or draft data never appears; each statement header shows company, currency,
period, basis ("posted entries up to <date>") and a "generated at" stamp; no compliance claim.
Design: the statement is a `Panel` with an indented, collapsible account-group tree (group rows bold, subtotal pills), numbers in
tabular figures with lighter decimals, negative in parentheses, a sticky header with period columns, Export (CSV, PDF) and a
"Compare" select. See `docs/design/paused-features-concepts.md` for the component language.

## Gap 2: the administrator's control tower (R2)

A dedicated **Dashboard** for administrators (role-based variants for finance, purchasing, sales, warehouse, production), built from
the existing chart components and KPI tiles, with company, period and currency filters in a `FilterBar`:

1. **Business pulse (top KPI row):** revenue, expenses, net result, cash position, receivables, payables (each with trend vs prior
   period).
2. **Money:** revenue vs expense line (12 months), cash position line, receivables and payables aging donuts, top 5 customers by
   revenue, top 5 suppliers by spend.
3. **Operations:** open purchase orders by status, orders awaiting approval with age buckets, goods received vs ordered,
   on-time delivery rate, inventory value by warehouse, low-stock and slow-moving items, stock turnover, production orders by status,
   shortages.
4. **Sales:** quotation to order to invoice funnel, orders by status, delivery backlog, collections due this week.
5. **Control and risk:** ledger integrity status and last check, last backup and restore test, failed sign-ins and locked users,
   pending approvals older than N days, duty-separation conflicts (when SoD exists), unusual postings (rule-based: very large,
   weekend, round-number, duplicate supplier invoice), open exceptions count.
6. **Activity feed:** the latest audit entries in plain language ("Carol posted JE-2026-000112").

Every tile is a link to the screen that explains it (drill-through); every chart has a text reading; empty tiles say what to do
("No journal entries yet: add the starter chart"). Insights are plain rules, not AI; wording says what was measured and over what
period. Performance: one summary endpoint per section, cached 60 s, queries use indexes and date-bounded scans; nothing blocks
first paint (skeletons, not spinners).

## Gap 3: other SAP-standard reporting and analytics (R3)

Listed so nothing is forgotten; each needs its own small plan before building.

- Drill-down / drill-through from any report number to the underlying documents; "where used" and document flow graph.
- Ad hoc analysis: pivot (rows, columns, measures) on the report builder, saved layouts, scheduled e-mail of a report (needs e-mail).
- Custom dashboards: users compose tiles from saved reports and pin them (SAP "Fiori launchpad" tiles).
- Consolidation across companies with currency translation and intercompany elimination.
- Profitability analysis (by product, customer, region), product costing and variance.
- Bank reconciliation and cash management; payment run proposals; dunning letters.
- Asset accounting (depreciation runs, asset register reports).
- Financial close cockpit: checklist of period-end tasks with status and owners.
- Tax and statutory reports per country pack; audit file exports.
- Inventory analytics: ABC classification, aging, valuation by method, obsolete stock.
- Workflow and process analytics: cycle times (requisition to PO, PO to receipt, invoice to payment), approval bottlenecks.
- Authorisation reports: who can do what, SoD violations, user access review.
- Data quality: duplicates in masters, missing tax IDs, unbalanced or stale drafts.

## Build order

1. **R1a** General ledger and account balances (needed for drill-down). **R1b** Profit and loss, balance sheet with comparison and
   drill-down. **R1c** Cash flow, budget vs actual.
2. **R2a** Control-tower dashboard with the tiles that already have data (money, operations, control and risk); **R2b** role variants.
3. **R3** in the order above, starting with drill-through and scheduled reports.

Definition of done for each: API endpoint with tenant RLS and tests on known demo data (including a P&L that ties to the trial
balance and a balance sheet that balances), screen in the design system, e2e on seeded data, an entry in the in-app guide, no claim
beyond what the report computes.
