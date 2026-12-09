# Roadmap to SAP-replacement breadth

Date: 2026-12-09. Status: proposed; the order is a recommendation for the product owner. Builds on
[ADR 0020](../decisions/0020-sap-style-module-map.md) (module map), [0014](../decisions/0014-extensibility.md) and
[0016](../decisions/0016-modular-platform.md). Gaps: [erpnext-gap-analysis.md](erpnext-gap-analysis.md). AI: [ADR 0030](../decisions/0030-ai-integration.md).

## What "SAP replacement" honestly requires beyond code

Code is the smaller part. A company replaces SAP only when all of these are true:

1. **Domain expertise per country.** Statutory accounting, VAT/GST/sales tax, e-invoicing mandates, payroll and labour law differ per
   country and change every year. Each needs a named expert (accountant, tax advisor, payroll specialist) who writes or reviews the rules.
2. **Certification and audit acceptance.** Many countries require certified or auditable accounting and e-invoicing software.
   Atlas holds no certifications. Obtaining them is a legal and organisational process, not a feature.
3. **Migration tooling and services.** Real customers move years of masters, open items and balances. This needs import tools, SAP and
   ERPNext extractors, reconciliation reports and people who run cut-overs.
4. **Partners and support.** Implementation partners, training, a support organisation and a security-response process.
5. **Production mileage.** Scale tests, upgrade paths, backups and disaster recovery, performance under real load, years of fixes.
6. **Ecosystem.** Integrations (banks, tax authorities, carriers, payment providers), documentation, translations, third-party modules.

## What Atlas will NOT claim

- No claim that any country's accounting, tax, e-invoicing or payroll rules are met until implemented, tested and reviewed by a
  qualified person for that country, and then only for the named version and country.
- No claim of certification, audit acceptance or legal compliance, anywhere, until a certificate exists.
- No "SAP replacement", "drop-in" or "complete ERP" language in the README or marketing until the breadth and the items above exist.
  Until then: "an open-source ERP foundation, procurement and inventory first".
- No performance or scale figures that were not measured and published with the method.
- No statement that AI features are accurate or safe beyond what the acceptance tests in ADR 0030 demonstrate.

## Work packages

Size: S (days), M (weeks), L (months, usually several people). **ADR?** = a domain-review ADR with a qualified reviewer must be accepted
before code (per ADR 0020). Packages with no dependency can start now and run in parallel.

| ID | Package | Depends on | Size | ADR? | Notes |
| --- | --- | --- | --- | --- | --- |
| P1 | Procurement completion: RFQ and quotes, contracts, price lists | none | M | no | Inside existing domain |
| P2 | Inventory completion: adjustments and counts, reservations, batches and serials | none | M | no | Valuation waits for F3 |
| P3 | Platform: scheduled jobs (user-visible, tenant-scoped) | none | S | no | Builds on the outbox worker |
| P4 | Platform: notification centre (in-app, email) | P3 | M | no | Subscribes to events |
| P5 | Platform: i18n (message catalogues, locale formats) | none | M | no | Frontend first, server messages after |
| P6 | Platform: import/export framework (CSV, templates, dry run, error report, idempotent re-run) | none | M | no | Foundation for X1 to X3 |
| P7 | Platform: workflow designer (generalise approvals to per-document state machines) | none | L | yes | Declarative data evaluated in Rust (ADR 0014 step 2, extended) |
| F1 | Finance foundation: chart of accounts, fiscal years and periods, journals, posting, reversal | ADR only | L | yes, first | Largest risk. Accounting reviewer required |
| F2 | AP: supplier invoices, payments, three-way match, automatic postings from goods receipts | F1, P1 | L | yes | Goods received / invoice received clearing |
| F3 | Valuation: moving average, FIFO, stock-to-GL postings | F1, P2 | M | yes | |
| F4 | Multi-currency: currencies, rates, revaluation, exchange differences | F1 | M | yes | |
| F5 | Tax engine: tax codes, rules as data, withholding | F1 | L | yes | Rules arrive through localisation packs (L1) |
| F6 | Bank reconciliation, payment runs | F2 | M | yes | |
| S1 | Sales: customers, quotations, sales orders, delivery, billing | F1, P2 | L | yes | Receivable invoices post through F1 |
| S2 | AR: receivables, receipts, dunning | S1, F1 | M | yes | |
| C1 | Controlling: cost centres, profit centres, allocations, internal orders | F1 | L | yes | |
| M1 | Manufacturing: BOM, work centres, routings, production orders, backflush | P2, C1, F3 | L | yes | Subcontracting follows |
| PM1 | Maintenance: equipment, notifications, orders, preventive plans, spare parts | P2, C1 | M | yes | |
| H1 | HR core: employees, organisation, leave, attendance | none | M | yes | Personal data: privacy review |
| H2 | Payroll | H1, F1 | L | yes, per country | Last; one country at a time with a local expert |
| Q1 | QM: inspection plans and lots | P2, S1 or F2 | M | yes | |
| W1 | WM: bins, putaway, picking tasks | P2 | L | yes | |
| PS1 | Projects: tasks, timesheets, project costing | C1 | M | yes | |
| A1 | Fixed assets: register, depreciation | F1 | M | yes | |
| R1 | Reporting layer (the "HANA role" of ADR 0020): read models, views over ledgers, dashboards, report builder, print formats | grows with F1, S1 | L | no | Starts once F1 posts; one report set per module |
| L1 | Localisation packs as installable data: chart-of-accounts templates, tax codes, statutory report definitions, formats, per country | F1, F5, P6 | M per country | yes, per country | Data, not code; versioned; owned by a named country maintainer |
| X1 | Data migration from CSV | P6 | M | no | |
| X2 | Data migration from ERPNext | P6 and the target modules | M | no | ERPNext's data model must be studied first; nothing assumed |
| X3 | Data migration from SAP (extract formats, open-item cut-over) | P6, F1, F2 | L | no | Needs SAP-experienced consultants |
| MB1 | Mobile / PWA: installable, scan flows for receipts and counts | P2 | M | no | Offline writes need their own ADR |
| AI1 | AI integration, stages in ADR 0030 | accepted ADR 0030 | S to L per stage | no | Independent of the domains; each tool arrives with its domain |
| E1 | Extensions: user-defined objects, Wasm logic | repeated demand | L | yes | Deferred by ADR 0014 |

## Suggested sequencing

1. **Now, in parallel**: P1, P2, P3, P5, P6, AI1 stage 0, and the F1 domain-review ADR (the long pole is finding the accounting reviewer).
2. **After F1 is accepted**: build F1, then F2, F3, F4 in parallel; P4 and P7 alongside.
3. **After F1 posts reliably**: S1 then S2, C1; R1 starts; X1 ships.
4. **Then**: M1, PM1, A1, F5 with the first localisation pack L1 (one country, one reviewer, fully tested before the next).
5. **Last**: H1, H2, Q1, W1, PS1, X2, X3, MB1, E1, as demand and expertise allow.

The product owner can reorder; ADR 0020 notes that reordering is cheap while later modules are unbuilt. Every package keeps the
repository rules: Rust owns the rules, tenant RLS, append-only ledgers, audit in the same transaction, a manifest, and no new
dependency without a stated reason.

## Honest effort note

Packages marked L are measured in team-months each. The whole list is a multi-year programme for a funded team, and longer for a
small one. Correctness (reviewers, tests) sets the pace, not typing speed.
