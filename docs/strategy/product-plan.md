# Atlas product plan (living document)

How to use this file: it is the single plan for turning Atlas into a sellable, SAP-class, open-source ERP that any organisation can set up alone. Re-read section 1 and 2 before every planning session, pick the next work packages from section 5, hand each one to an agent or contributor with the template in section 7, and update the status column when a PR merges. Do not add features outside a workstream without adding the workstream first.

Related: `PROJECT_BLUEPRINT.md` (architecture), `docs/strategy/roadmap.md` (module-level work packages), `docs/strategy/erpnext-gap-analysis.md` (unverified comparison), `docs/decisions/` (ADRs).

## 1. Product statement

Atlas is one ERP that a 5-person workshop and a 5,000-person group can install in an afternoon, configure to their own business without code, and grow into: finance, procurement, inventory, sales, manufacturing, controlling and more, sharing one record, one permission model and one audit trail. AI is optional and never writes on its own.

"Sellable" means a stranger can: (1) install it, (2) create their organisation, (3) get their people and data in, (4) run a real process end to end, (5) trust the numbers, and (6) get help, with no call to us.

## 2. Honest state (2026-12-12)

Since the first version of this plan: setup wizard, checklist and invitations; notifications, global search and role Home; order-to-cash (customer invoices, receipts, aging, statements); moving-average valuation with GRNI/COGS posting (opt-in per company); workflow engine for purchase orders, requisitions and supplier invoices; more imports and CSV exports; README and public site. In flight: tax engine, print and branding, reporting layer.

Working and merged: tenancy and RLS, roles and permissions, audit, custom fields, saved views, approvals; master data; procurement (requisition to PO to receipt); inventory (ledger, transfers, counts, reservations, reports); finance foundation (accounts, periods, journals, AP with three-way match, payments, aging); sales (quotation, order, delivery, credit check); controlling foundation; manufacturing foundation (BOM, production orders); CSV import; AI stage 0 and Anthropic provider; container install; free local checks.

What is still weak, in the owner's words and by review:

| Gap | Why it hurts |
|---|---|
| Modules are islands | A delivery does not create an invoice or a journal; a receipt does not post GRNI; manufacturing does not post cost; Home shows counts, not a connected process |
| No guided setup | A new organisation lands in an empty app: no company, chart of accounts, units, warehouses, numbering, roles or users prepared |
| Onboarding of people | No invitation flow, no first-login checklist, no role templates by job |
| Navigation | Dozens of flat menu items; no apps/launchpad idea; no role-based start |
| Data in and out | CSV import for 4 entities only; no export per entity, no SAP/ERPNext/Odoo migration paths, no templates |
| Industry fit | One generic shape; no packs for retail, services, manufacturing, trading, non-profit, education |
| Localisation | No tax engine, no country charts, no i18n, no multi-currency revaluation |
| Reporting | Fixed reports; no report builder, dashboards per role, scheduled exports |
| Product surface | README and public site describe the early procurement slice only |
| Trust | Sign-in works but is plain; no SSO setup UI, MFA policy, password policy UI, session list |

## 3. Principles (do not trade these away)

1. One ecosystem: every business document links to the documents before and after it, and posting one side effects the others through a documented, tested rule (section 4).
2. Zero-code setup first: anything an organisation must decide is a guided choice with a sensible default, not a developer task.
3. Rust owns rules, permissions and writes; the UI never invents business logic. AI proposes, humans commit.
4. Money and quantities are exact; ledgers append-only; correct by reversal.
5. Every tenant table: RLS, composite `(tenant_id, id)` FKs, audit in the same transaction.
6. Free to run: no paid CI or SaaS dependency; local checks are the gate (ADR 0034).
7. Honest claims: no compliance, accounting-correctness or performance claim without evidence (ADRs say "foundation slice, no expert review" until true).

## 4. The ecosystem model (the part that makes it SAP-like)

One chain of documents, each step creates and links the next. Every arrow is a work package in section 5 (EC-xx).

```
Sales:        Quotation -> Sales order -> Delivery -> Customer invoice -> Receipt (AR) -> Journal
Procurement:  Requisition -> PO -> Goods receipt -> Supplier invoice (3-way match) -> Payment (AP) -> Journal
Production:   Sales order / reorder -> Production order -> Component issue -> Finished receipt -> Cost -> Journal
Stock:        Every movement is a ledger row; valuation feeds Journal (GRNI, COGS, WIP)
Control:      Every journal line can carry a cost centre; budgets compare to actuals
Cross links:  Any document shows "Related documents" both ways and a timeline of audit events
```

Rules that make it an ecosystem, not a menu: (a) a document knows its predecessor and successors (`source_type`, `source_id` everywhere); (b) status of a source reflects the successors (ordered, delivered, invoiced, paid); (c) "Create next document" is a button on every document, prefilled; (d) one posting engine turns business events into journals via configurable account determination; (e) Home and module dashboards are built from the same documents, not separate counters.

## 5. Workstreams and work packages

Status: `todo`, `doing`, `done`. Size: S (days), M (1-2 weeks), L (more). Each package needs an ADR if it adds a domain or changes a rule.

### A. Onboarding and setup (highest priority for "sellable")

| ID | Package | Size | Status |
|---|---|---|---|
| A1 | First-run organisation wizard: name, country, currency, fiscal year, industry pack, modules to switch on; creates company, chart of accounts, periods, units, warehouse, numbering, standard roles | L | done |
| A2 | Industry packs (data + switches + roles + sample process): trading, retail, manufacturing, services, non-profit; pack = versioned JSON applied idempotently | L | todo |
| A3 | User invitations by email link with role template, expiry, resend, revoke; first-login checklist per role | M | done |
| A4 | Setup assistant: a persistent checklist (company, users, products, opening stock, opening balances, first document) with live completion state | M | done |
| A5 | Organisation self-signup for hosted/self-hosted installs with email verification; admin bootstrap without shell scripts | M | todo |
| A6 | Demo data toggle (sample org that can be wiped) | S | todo |
| A7 | SSO and password policy UI (OIDC providers, MFA enforcement, session list and revoke) | M | todo |
| A8 | Sign-in polish: remember-me, password-manager friendly forms, forgot-password, localised, brand per organisation | S | done |

### B. Navigation and experience

| ID | Package | Size | Status |
|---|---|---|---|
| B1 | Collapsible sidebar sections (done); next: app launchpad on Home, pinned and recent items, per-role start page | M | done |
| B2 | Role workspaces on Home: buyer, warehouse, sales, accountant, planner, admin, executive, each a composed set of KPI, work queue, charts | M | done |
| B3 | Global search across documents with filters; command palette actions ("create PO for supplier X") | M | done |
| B4 | Related documents panel and document flow diagram on every record | M | todo |
| B5 | Notifications centre and tasks (approvals, shortages, overdue) with email digest | M | done |
| B6 | Mobile layout for warehouse tasks (receive, count, pick) | L | todo |
| B7 | Theme and white-label per organisation (logo, colours) | S | todo |

### C. Ecosystem links (EC)

| ID | Package | Size | Status |
|---|---|---|---|
| EC1 | Customer invoice (AR) from delivery or order; AR receipts; AR aging; customer statement | L | done |
| EC2 | Posting engine: account determination table (event, company, product group -> accounts); used by AP, AR, stock, manufacturing | L | done |
| EC3 | Goods receipt posts GRNI and stock valuation; AP match clears GRNI; price variance | L | done |
| EC4 | Delivery posts COGS and relieves stock valuation; reversal restores | M | done |
| EC5 | Manufacturing: order costing (material, labour, overhead), WIP and variance journals | L | todo |
| EC6 | Sales order -> production order and reorder-point -> requisition suggestions (MRP-lite) | M | todo |
| EC7 | Source/target links and status roll-up on all documents (ordered, delivered, invoiced, paid) | M | doing |
| EC8 | Cost centre defaults from user, warehouse, product group; allocation cycles | M | todo |
| EC9 | Landed cost, returns (purchase and sales), credit and debit notes | L | todo |
| EC10 | Valuation methods (moving average, FIFO) per product, period-end revaluation | L | todo |

### D. Data and information management

| ID | Package | Size | Status |
|---|---|---|---|
| D1 | Import: CSV for suppliers, products, customers, conversions, accounts, cost centres, opening stock, BOMs, opening balances (done, ADR 0040); price lists still to do | M | done |
| D2 | Export per entity and report (CSV done, ADR 0040; XLSX and scheduled export open) | M | doing |
| D3 | Migration kits: ERPNext, SAP (MM/SD/FI flat files), Odoo, QuickBooks mappings with dry-run | L | todo |
| D4 | Attachments on documents (storage abstraction: disk, S3-compatible) with virus-scan hook | M | todo |
| D5 | Data dictionary, custom fields everywhere, custom document types (lightweight) | L | todo |
| D6 | Retention, archiving, GDPR export and erase (anonymise master data, keep ledgers) | M | todo |
| D7 | Backup and restore UI and runbook, tested restore | M | todo |

### E. Platform

| ID | Package | Size | Status |
|---|---|---|---|
| E1 | Workflow designer: states, transitions, conditions, approvers per document type, stored as data, enforced by Rust | L | done |
| E2 | Rules and automations (when X then notify/create task), signed webhooks (exists) with templates | M | todo |
| E3 | Reporting layer: query builder over documents, saved reports, dashboards per role, pivot, charts | L | todo |
| E4 | Print and PDF templates (invoice, PO, delivery note) with branding and languages | M | todo |
| E5 | Public API with scoped tokens, rate limits, OpenAPI docs, SDK samples | M | todo |
| E6 | i18n and RTL, number/date formats per user, translation workflow | L | todo |
| E7 | Multi-company, inter-company, consolidation | L | todo |
| E8 | Performance: pagination everywhere, indexes reviewed, load test with 1M ledger rows, published numbers | M | todo |
| E9 | Observability: health, metrics, structured logs, admin diagnostics page | S | todo |

### F. More business areas

| ID | Package | Size | Status |
|---|---|---|---|
| F1 | Localisation packs: tax engine (VAT/GST/sales tax), country charts, e-invoicing adapters (one country first) | L | todo |
| F2 | Banking: statement import, reconciliation, payment runs | L | todo |
| F3 | Fixed assets and depreciation | M | todo |
| F4 | Maintenance (equipment, plans, work orders) | L | todo |
| F5 | HR and payroll foundation (employees, leave, expenses; payroll per country pack) | L | todo |
| F6 | Projects and timesheets (services) | L | todo |
| F7 | CRM (leads, opportunities) feeding quotations | M | todo |
| F8 | Quality (inspections, non-conformance) and batch/serial tracking | L | todo |
| F9 | Point of sale (retail) | L | todo |
| F10 | Warehouse management: bins, putaway, picking waves | L | todo |

### G. AI (optional layer, ADR 0030)

| ID | Package | Size | Status |
|---|---|---|---|
| G1 | Stage 0 and Anthropic provider | M | done |
| G2 | Write proposals: AI drafts a document, human reviews and commits; diff view | L | todo |
| G3 | Document understanding: supplier invoice and PO PDF to draft, with confidence and source highlight | L | todo |
| G4 | Insights: anomalies (price spikes, duplicate invoices), forecasts for reorder, explain-this-number | L | todo |
| G5 | Setup copilot: describe your business, get an organisation pack proposal | M | todo |
| G6 | Encrypted key storage, per-role AI switches, usage and cost report | M | todo |

### H. Product surface and trust

| ID | Package | Size | Status |
|---|---|---|---|
| H1 | README rewrite: what it is, screenshots, 10-minute install, module map, roadmap link, contributing | S | done |
| H2 | Public website: product tour per module, industries, pricing-free "run it yourself" page, docs links, comparison (only verified claims) | M | done |
| H3 | Documentation site: user guide per role, admin guide, API reference, tutorials ("run a purchase to pay cycle") | L | todo |
| H4 | Release process: versions, changelog, upgrade and migration notes, signed images | M | partial: versions, changelog, release checklist, upgrade notes (ADR 0053); signed images todo |
| H5 | Security: threat model, dependency audit job (local), pen-test checklist, vulnerability policy | M | todo |
| H6 | Accessibility and UI quality gates (axe in e2e exists), visual regression | M | todo |
| H7 | Accountant and domain expert reviews recorded in ADRs; remove "foundation slice" caveats as they complete | ongoing | todo |


### Workstreams I to M (added 2026-12-12 from `sap-research.md`)

| ID | Package | Status |
|---|---|---|
| I1 | Own identity: native sign-in, password reset, sessions, invitation accept; the only identity mode (ADR 0046, 0051) | foundation done (no MFA, SMTP or SSO yet) |
| I2 | Optional OIDC SSO per organisation | todo |
| J1 | Self-service organisation sign-up, one tenant per organisation, first admin (ADR 0047) | todo |
| J2 | Per-organisation address (subdomain), custom domain mapping, host-based tenant resolution | todo |
| K1 | Trading partners: buyer invites supplier, supplier invites buyer, accept links organisations (ADR 0052) | foundation done (no product mapping, no rate limit on the public preview) |
| K2 | Supplier portal: confirm PO, ship notice, invoice back, status both ways (ADR 0052) | foundation done (one ship notice and one invoice per order; invoices arrive as drafts, never auto-posted) |
| K3 | Customer portal: quotes, orders, invoices, payments to a customer's own org | todo |
| L1 | One-command self-host (compose + installer + backup) | todo |
| L2 | Free public deployment guide and demo instance | todo |
| M1 | Role spaces: landing home per role, "why hidden" hints (ADR 0049) | done |


### Workstream N: engineering foundations (from `docs/architecture/system-design-checklist.md`)

| ID | Package | Status |
|---|---|---|
| N1 | API hardening: request timeout, body limit, compression, security headers, graceful shutdown, liveness/readiness, configurable pool with acquire and statement timeouts | done (ADR 0050) |
| N2 | Generic idempotency keys for all create endpoints; per-tenant API rate limit | done (ADR 0050) |
| N3 | Load test script and recorded capacity numbers; index and `EXPLAIN` review; partition/archival plan for ledgers and audit | partial: load tool, capacity numbers, `EXPLAIN` review and fixes done (ADR 0054); partition/archival plan, multi-instance and separate-host runs, trigram search still todo |
| N4 | Metrics endpoint (rate, errors, latency, pool, outbox depth), JSON logs, operations runbook | done (ADR 0050) |
| N5 | Scheduled backups and restore drill, `cargo audit`/`deny` in checks, upgrade and rollback doc | partial: upgrade, rollback and version done (ADR 0053); scheduled backups, restore drill and audit in checks still todo |

### Workstream O: audit-readiness and compliance (added 2026-12-12; full plan in `docs/strategy/compliance-roadmap.md`)

Principle: Atlas is open source and self-hosted, so each deploying company carries its own legal compliance. Atlas's job is a
country-agnostic core that is **audit-ready by construction**, plus country packs that others can add. No certification is claimed
(ADR 0007-style honest claims rule). Today: append-only ledgers, audit log and segregation on purchase approval exist; the rest below does not.

| id | Package | Status |
|---|---|---|
| O1 | Tamper-evident ledger: SHA-256 hash chain on posted journal entries and the audit log, plus `atlas-api audit verify-chain` for auditors | foundation slice done (ADR 0055, migration 0056): per-company journal chains and a per-tenant audit chain written by triggers, `audit verify-chain`/`head --sign`/`backfill`, status page; no expert review; a database owner can rewrite a whole chain unless heads are exported (see `docs/operations/audit-chain.md`) |
| O2 | Gapless numbering per legal entity **and fiscal year** for invoices, credit notes and journals, with a test that proves no gaps after rollbacks | foundation slice done (ADR 0056, migration 0057): fiscal years per company, numbers `<prefix>-<year>-<seq>` taken at posting for customer invoices, credit notes (the void), journal entries, receipts, payments and supplier invoices; concurrency, rollback and legacy-data tests; `atlas-api audit numbering`; no expert review, no per-country rules |
| O3 | Segregation of duties as policy: configurable conflicting-permission pairs (create supplier vs approve payment, post vs approve), enforced and reported | partial: purchase order, requisition, stock count only |
| O4 | Standard audit exports: SAF-T (XML) first, then general ledger CSV for auditors | not started |
| O5 | E-invoicing: UBL 2.1 / Peppol BIS 3.0 generator, validated against the official schemas in tests | not started |
| O6 | Localisation layer: country packs as separate crates behind one trait (tax rules, invoice format, government API connector, bring-your-own credentials); first pack chosen by the owner | not started |
| O7 | Credit notes and reversal rules reviewed against the pack's rules; period lock evidence; retention and export on exit | partial: reversal and period lock exist |
| O8 | Change management evidence: ADRs, signed commits, release checklist, changelog, upgrade tests | partial: done in ADR 0053 and the release checklist; compliance-change log not started |
| O9 | Security evidence: `cargo audit`/`deny` in checks, dependency licence check, third-party penetration test report when funded | partial: licence check exists; audit not in checks |
| O10 | Compliance test suite published in the repository (rounding, credit notes, schema validity) so auditors and country partners can re-run it | not started |

Out of scope for the project itself, and paid for by whoever needs them: ISO 27001 / SOC 2 for a hosted service, local legal entities,
and formal attestations (for example German or French audits). Atlas will document what an auditor can verify, not claim certification.

### Workstreams P and Q: evidence and regional foundation (added 2026-12-12; detail in `docs/strategy/gap-analysis.md`)

| id | Package | Status |
|---|---|---|
| P1 | File attachments on documents (hashed, tenant-scoped store) | not started |
| P2 | Document of record: server-side PDF archived at issue time | not started |
| P3 | Proof of delivery (name, time, signature or photo, link for carrier or customer) | not started |
| P4 | Real e-mail sending with a send log | not started |
| P5 | Evidence pack per transaction | not started |
| P6 | Comments, mentions, assignments, timeline | not started |
| P7 | Retention and legal hold | not started |
| Q1 | Multi-currency and revaluation | foundation slice done (ADR 0057): ISO 4217 catalogue, base currency per company, append-only daily rates (ECB reference rates, opt-in fetch, or manual) with a documented triangulation rule, `exchange_rate` frozen on purchase orders, quotations, sales orders and invoices, foreign-currency invoices post to the ledger in the base currency, base equivalents in the UI. Realised exchange gain or loss at payment and receipt: done (ADR 0062). Month-end revaluation of open invoices: done (ADR 0062). Not built: foreign-currency bank balances, foreign-currency reports |
| Q2 | Fiscal calendar, period close | foundation slice done with O2 (ADR 0056): fiscal years (open/closed, no overlap, contiguity warning), periods linked to a year, a year closes only when its periods are closed, reopen is its own permission and audited; no year-end rollover or balance carry-forward |
| Q3 | Translations and right-to-left | not started |
| Q4 | Country chart-of-accounts and tax packs | not started |
| Q5 | Canonical e-document model with UBL/Peppol, then Saudi and India adapters | not started |

## 6. Suggested order (each step leaves a sellable increment)

1. **Setup you can show**: A1, A4, A8, B1, H1. A new organisation reaches a first posted document unaided.
2. **People**: A3, A7, B2 per-role Home, B5.
3. **Order-to-cash and procure-to-pay closed**: EC2, EC1, EC3, EC4, EC7, B4. Documents link, journals post, numbers reconcile.
4. **Data in and out**: D1, D2, D3 (ERPNext first), D4.
5. **Make it adaptable**: E1 workflows, E3 reporting, E4 print, A2 industry packs.
6. **Make it global**: F1 first country pack, E6 i18n, multi-currency.
7. **Widen**: manufacturing costing EC5/EC6, F2 banking, F3 assets, F5 HR, F4 maintenance, F7 CRM.
8. **Smarter**: G2 to G5.
9. **Public launch**: H2, H3, H4, H5 and performance numbers E8.

## 7. How to run a work package (agent or human)

Prompt skeleton: *Read CLAUDE.md, this plan section for package <ID>, the ADRs it names. Write the ADR first if it adds a domain or changes a rule (status wording as in ADR 0035). Branch `feat/<name>` from fresh `origin/main`. Migration number: next free above `ls database/migrations` and open PRs (`gh pr list`). Pages first, manifest last. Tests: sqlx for rules and RLS, one e2e spec. Run `scripts/check.sh`, regenerate OpenAPI and `gen:api`. Commit with `-s` and the trailer, open a PR, list checks run and not run.* Then the coordinator runs `scripts/e2e-isolated.sh` once, serially, rebases, merges, and updates the status column here.

Definition of done for any package: rules enforced server-side and tested; RLS and audit present; permission names added and seeded to sensible roles; empty, loading and error states in the UI; related-documents links where documents are involved; docs page or README line; plan status updated.

## 8. Scorecard (review monthly)

Measure, do not claim: time from `install.sh` to first posted invoice (target 30 minutes), number of documents with working successor/predecessor links (target all), setup steps needing a developer (target 0), e2e specs green, ledger rows handled at p95 latency under target, migrations tested forward on a copy of a previous release.


## Workstream R: reporting, financial statements and dashboards

See [reporting-and-dashboards-plan.md](reporting-and-dashboards-plan.md). R1 financial statements (general ledger, P&L, balance sheet, cash flow, budget vs actual), R2 administrator control tower and role dashboards, R3 other SAP-standard analytics (drill-through, pivots, consolidation, close cockpit). Status: planned; owner priority after the redesign sweep.
