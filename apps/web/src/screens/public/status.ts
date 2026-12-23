// What the public site says about the product, in one place. Every line was checked against the code, the module manifests, the
// tests and the ADR status lines on 2026-12-23 (the findings table is in the pull request that last changed this file).
// Rules: Working = built and covered by automated tests, with no pending expert review named in its ADR.
// Foundation = built and tested, but its ADR says it was accepted without a qualified reviewer, or it is a first slice.
// Planned = no code. No metrics, quotes, logos, certifications or comparisons: none exist. Keep README.md in step.
export type Status = 'Working' | 'Foundation'

export type ModuleInfo = {
  id: string
  name: string
  status: Status
  /** What is built, as a short sentence. */
  text: string
  /** What is not built yet, said plainly. */
  limits: string
  /** Why this label, with the ADR that says so (path under docs/). */
  why: string
  adr?: string
}

export const MODULES: ModuleInfo[] = [
  { id: 'procure', name: 'Procure', status: 'Working',
    text: 'Requisitions, purchase orders with second-person approval or your own workflow, partial goods receipts with reversal, suppliers, and purchase orders by e-mail.',
    limits: 'No requests for quotation, contracts or price lists.',
    why: 'Built and covered by database and browser tests. Its rules are about people and documents, not accounting.' },
  { id: 'stock', name: 'Stock', status: 'Working',
    text: 'An append-only movement ledger, warehouses, transfers, counts, reservations, reorder levels with alerts, and stock reports.',
    limits: 'No batches, serial numbers or bin locations. Stock valuation and its postings to the ledger are listed under Finance.',
    why: 'Built and covered by database and browser tests.' },
  { id: 'sell', name: 'Sell', status: 'Working',
    text: 'Customers with payment terms and credit limits, quotations, sales orders with a credit-limit check, deliveries that take stock out, and documents by e-mail.',
    limits: 'No sales returns, price lists or customer portal. Billing is listed under Finance.',
    why: 'Built and covered by database and browser tests.' },
  { id: 'finance', name: 'Finance', status: 'Foundation',
    text: 'Chart of accounts, fiscal years and periods, journals with reversal, trial balance, profit and loss, balance sheet and cash flow; supplier invoices with three-way match and payments; customer invoices, receipts, credit notes and statements; aging; tax codes and a tax summary; several currencies with exchange differences and month-end revaluation; stock valuation and posting; a tamper-evident chain over posted entries.',
    limits: 'No bank statement import or reconciliation, no payment runs, no fixed assets, no year-end close, no country-specific statutory reports.',
    why: 'Accepted for its foundation slice without a review by an accountant or tax adviser. Its rules are neutral defaults and no compliance claim is made for any country.',
    adr: 'decisions/0013-finance-domain-review.md' },
  { id: 'controlling', name: 'Controlling', status: 'Foundation',
    text: 'Cost centres, a cost-centre dimension on journal lines, annual budgets, budget against actual, and a cost-centre report.',
    limits: 'Budgets are annual with no monthly phasing, and there are no allocations, profit centres or internal orders.',
    why: 'A first slice. The module map requires a domain-review ADR for controlling and none has been accepted.',
    adr: 'decisions/0012-sap-style-module-map.md' },
  { id: 'manufacturing', name: 'Manufacturing', status: 'Foundation',
    text: 'Bills of materials, production orders, backflush completion and its reversal, and component shortages.',
    limits: 'No routings, work centres, labour or overhead costing, or work in progress. Components are issued at average cost.',
    why: 'A first slice. The module map requires a domain-review ADR for manufacturing and none has been accepted.',
    adr: 'decisions/0012-sap-style-module-map.md' },
  { id: 'reports', name: 'Reports and dashboards', status: 'Working',
    text: 'A report builder over your own data, saved and shared reports, pinned tiles on Home, dashboards, the control tower, and a glossary of your company’s terms.',
    limits: 'No pixel-perfect statutory formats, no scheduled report e-mails.',
    why: 'Built and covered by database and browser tests. Reports only show what the viewer may already read.' },
  { id: 'ask', name: 'Ask Atlas', status: 'Foundation',
    text: 'An optional assistant that answers questions with read-only lookups and the asker’s own permissions, shows the lookups it made, and never writes. Off until an administrator turns it on; without a model it offers rule-based example reports.',
    limits: 'Tested with a built-in test model. How well a real model answers has not been measured, so no accuracy claim is made.',
    why: 'A first slice of ADR 0035.',
    adr: 'decisions/0035-ask-atlas.md' },
  { id: 'import', name: 'Data import and export', status: 'Working',
    text: 'Guided CSV import for suppliers, products, customers, unit conversions, chart of accounts, cost centres, opening stock, bills of materials and opening balances, with a dry run and an error report; CSV export of lists.',
    limits: 'No migration kits for other ERP systems yet. A file may have up to 5,000 rows.',
    why: 'Built and covered by database and browser tests. Imports use the same rules as typing a record.' },
  { id: 'platform', name: 'Platform and administration', status: 'Working',
    text: 'Organisations that never see each other, roles and permissions, an audit log, custom fields, saved views, signed webhooks, configurable approval workflows, branding and printed documents with signature lines, e-mail through your own SMTP account, setup wizard with four starter packs, and module switches.',
    limits: 'No single sign-on, English only, and no SDK or documentation site for the API (it publishes its OpenAPI description at /openapi.json). The partner network (ADR 0026) and the ledger integrity chain (ADR 0028) are foundation slices without legal or audit review.',
    why: 'Built and covered by database and browser tests.' },
]

export type Step = { label: string }
export const CHAINS: { title: string; steps: Step[] }[] = [
  { title: 'Procure to pay', steps: [{ label: 'Requisition' }, { label: 'Purchase order' }, { label: 'Goods receipt' }, { label: 'Supplier invoice' }, { label: 'Payment' }, { label: 'Ledger' }] },
  { title: 'Quote to cash', steps: [{ label: 'Quotation' }, { label: 'Sales order' }, { label: 'Delivery' }, { label: 'Customer invoice' }, { label: 'Receipt' }, { label: 'Ledger' }] },
]

/** Nothing here has code behind it, except where the line says what exists. */
export const PLANNED: { name: string; text: string }[] = [
  { name: 'Banking', text: 'Bank statement import, reconciliation and payment runs. Payments and receipts post to a bank account today, but nothing is matched against a statement.' },
  { name: 'Country packs and e-invoicing', text: 'Country charts of accounts, statutory reports and e-invoicing formats, one country at a time. Tax codes and a tax summary exist; the country rules do not, and each needs a named reviewer.' },
  { name: 'A designer for document states', text: 'Approval steps are configurable today. Sales orders, customer invoices and journal entries can be defined but their actions do not check a workflow yet, and there is no designer for states and transitions.' },
  { name: 'Manufacturing costing', text: 'Routings, work centres, labour and overhead costing, and work in progress.' },
  { name: 'HR and payroll', text: 'Employees, leave, expenses and payroll, one country at a time. Nothing exists yet.' },
  { name: 'Maintenance', text: 'Equipment, plans and work orders. Nothing exists yet.' },
  { name: 'More industry packs', text: 'Four starter packs exist (trading, manufacturing, services, retail). Others, and packs with sample processes, are not built.' },
  { name: 'Returns and landed cost', text: 'Purchase and sales returns and landed cost. Voiding an invoice issues a credit note today.' },
  { name: 'Mobile and offline', text: 'The screens adapt to a phone, but there are no scan flows, no installable app and no offline writes.' },
  { name: 'Translations', text: 'The interface is English only. A language choice is stored per person, but no other language exists.' },
]
