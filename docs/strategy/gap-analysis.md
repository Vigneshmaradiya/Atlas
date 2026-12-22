# Where Atlas stands against ERPNext and SAP, and what to build

Status: plan, 2026-12-12. Atlas rows were checked in this repository today. ERPNext and SAP rows are from general product
knowledge and were NOT re-verified against their current documentation in this pass: treat them as a working list and check
each row before it appears on the public website (H2 rule: only verified claims).

## Decision recorded (owner, 2026-12-12)

Do not pick one country. Build a **region-neutral core plus country packs**, so most major regions work. How:

- One internal **canonical e-document** model (invoice, credit note, delivery note, order) shaped like the EN 16931 semantic
  model. UBL 2.1 / Peppol BIS is its first output. Saudi Arabia's format is also UBL 2.1 based (plus signing and QR), and India's
  e-invoice is a JSON schema mapped from the same fields, so each country is an adapter, not a rewrite.
- Country packs are separate crates (tax rules, chart of accounts, number and date formats, e-document adapter, optional
  government connector). Deploying companies use their own government credentials. Atlas is never a clearing intermediary.
- Prerequisites that every region needs and Atlas lacks today: multi-currency, fiscal calendar, translations including
  right-to-left, and the evidence layer below.

## The biggest honest gap: proof and documents

Checked in the repository: print is the browser's print dialog only (ADR 0044); there is **no file attachment storage**, **no
server-generated PDF**, **no archived copy of a document as issued**, **no proof of delivery** (the delivery document is
internal), and e-mail goes to an outbox table with no sending. An auditor, a customer or a court asks for exactly these.

| id | Package | Notes |
|---|---|---|
| P1 | File attachments on any document: tenant-scoped store (local disk by default, S3-compatible optional), size and type limits, SHA-256 stored, access through the same permissions | needs an ADR (storage, malware scanning hook, retention) |
| P2 | Document of record: at post/issue time render a server-side PDF (with the organisation's branding and language), store it immutably with its hash and version; re-print always gives the archived copy | uses P1; stops "print today differs from what was issued" |
| P3 | Proof of delivery: confirmation with name, time, optional signature or photo, via a link for the carrier or the customer (partner portal when connected); links to the delivery note and stock movement | |
| P4 | Real e-mail sending (SMTP settings per organisation) with a send log and bounce state; documents sent as PDF with the evidence reference | replaces the outbox-only mail |
| P5 | Evidence pack per transaction: order, receipt, three-way match, invoice, payment, with hashes and the audit trail, exportable as one archive | what an auditor asks for |
| P6 | Comments, mentions and assignments on documents; document timeline | ERPNext has this |
| P7 | Retention rules and legal hold per document type | |

## Regional foundation

| id | Package |
|---|---|
| Q1 | Multi-currency: currencies, daily rates, document and company currency, realised and unrealised revaluation. **Foundation done (ADR 0057):** ISO 4217 list, base currency per company, daily ECB reference rates (opt-in) and manual rates, `exchange_rate` on orders and invoices, invoices post in the base currency. Realised exchange differences on payments and receipts: done (ADR 0062). Month-end revaluation of open invoices done (ADR 0062). **Not built:** foreign-currency bank balances, foreign-currency reports |
| Q2 | Fiscal calendar and fiscal years per company, period close checklist (feeds O2) |
| Q3 | Internationalisation: translations, right-to-left layout, locale number and date formats, per-user language |
| Q4 | Chart of accounts and tax packs per country (VAT, GST with split components, sales tax, withholding) on the existing tax engine |
| Q5 | E-document canonical model and UBL/Peppol adapter (= O5), then Saudi and India adapters as packs (= O6) |

## Atlas against ERPNext (what to do to beat it)

| Area | ERPNext (to verify) | Atlas today | To lead |
|---|---|---|---|
| Accounting | multi-currency, bank reconciliation, budgets, assets, subscriptions, many country tax setups | double entry, AP, AR, tax engine, period lock, controlling | Q1, F2 banking, F3 assets, budgets, then Q4 packs |
| Stock | batch, serial, landed cost, quality inspection, warehouses | ledger, valuation, transfers, counts, reservations, receipts | batch/serial (F8), landed cost, bins (F10) |
| Buying and selling | quotes, orders, pricing rules, drop ship | full document chains, requisitions, approvals, partner exchange | pricing rules and discounts, returns and credit notes, blanket orders |
| Manufacturing | BOM, work orders, job cards, planning | BOM and orders foundation | MRP planning, routing, subcontracting |
| Documents | attachments, print format builder, email, comments | browser print only | P1 to P7 |
| People and projects | HR and payroll app, projects, timesheets, helpdesk | none | F5, F6, F7 (domain-reviewed ADRs first) |
| Customisation | custom doctypes, scripts, workflows, report builder, dashboards | custom fields, workflow engine, reports, role spaces | custom document types, rules (E2), dashboards |
| Platform | one codebase, single-tenant bench | multi-organisation with row-level isolation, native identity, partner network, upgrade checks, optional AI, typed API | keep: these are the real differentiators; publish load numbers |

## Atlas against SAP (what a company would miss)

| SAP capability | Atlas |
|---|---|
| Intercompany, consolidation, multiple ledgers | missing (E7) |
| Credit management, dunning, payment runs | missing (F2) |
| Advanced pricing conditions, rebates, availability checks | basic |
| GR/IR clearing, landed cost, period-end valuation runs | partial |
| Asset accounting, depreciation areas | missing (F3) |
| MRP, planning, shop-floor | missing |
| HR and payroll | missing |
| Authorisation concept with segregation-of-duties analysis | roles and per-document segregation only (O3) |
| Document archiving and legal retention | missing (P2, P7) |
| Business network (Ariba-like) | foundation exists (ADR 0052) |
| Audit and statutory reporting per country | missing (O1 to O6) |
| Fiori-style role launchpad | role spaces exist (ADR 0049) |
| 90+ country localisations | none yet (Q4, O6) |

## Suggested build order (one package at a time, each merged and tested)

1. Load test numbers (running).
2. **O1** hash chain and verify command, **O2** numbering per fiscal year (with **Q2**).
3. **P1, P2** attachments and archived PDF documents, **P3** proof of delivery, **P4** real e-mail.
4. **Q1** multi-currency, then **Q3** translations and right-to-left.
5. **Q5/O5** canonical e-document and UBL/Peppol, then **Q4** first tax and chart packs, then Saudi and India adapters.
6. **F2** banking, **F3** assets, pricing rules, returns and credit notes.
7. Domain-reviewed ADRs for HR, payroll and projects before any code.

Each domain ADR stays "foundation slice, no expert review, no compliance claim" until an accountant or local expert reviews it.
