# Atlas vs ERPNext: an honest gap analysis

Date: 2026-12-09. Status: living document. Purpose: say plainly where Atlas stands against ERPNext (and Frappe HRMS) so the roadmap
([roadmap.md](roadmap.md)) is built on facts, not hopes.

## How to read this

- **Atlas column** comes from this repository at the time of writing: domain crates `procurement`, `inventory`, `master-data`,
  `organisation`, `administration`; platform crates `audit`, `errors`, `identity`, `reliability`, `webhooks`; web modules `procurement`,
  `inventory`, `master-data`, `administration`; migrations 0001 to 0026.
- **ERPNext column**: only the README's stated key features were verified for this document (github.com/frappe/erpnext: accounting,
  order management, manufacturing, asset management, projects; Frappe Framework in Python and JavaScript; MariaDB; GPL-3.0).
  Everything else in the ERPNext column is **general knowledge, not re-verified here**, and is marked *(unverified)*. Before any public
  comparison is published, each unverified item must be checked against ERPNext's current documentation and a running instance.
- **Status**: `done` (built, tested, in `main`), `partial`, `missing`, `different` (deliberately not the same approach).
- Atlas is pre-production. "Done" means the slice exists with tests, not that it has been through years of real use. ERPNext has.

## The honest headline

ERPNext is a mature product with a very wide module list and years of production use. Atlas today covers **purchasing and
inventory only**, with stronger engineering foundations than a typical ERP at this stage. It does not beat ERPNext on breadth, and
will not for a long time. The plan is to match breadth module by module while keeping the foundations (see the last sections).

## Module by module

| Area | ERPNext (what it offers) | Atlas today | Status | Notes |
| --- | --- | --- | --- | --- |
| Accounting: GL, chart of accounts, journals, periods | Core module (README) | Nothing. No `finance` crate | **missing** | Biggest gap. Everything priced or valued depends on it |
| Accounts payable and receivable, payments, bank reconciliation | Offered *(unverified detail)* | Nothing | **missing** | Three-way match is blocked on it |
| Tax (rules, templates), multi-currency | Offered *(unverified detail)* | Per-line tax and units on purchase orders (ADR 0004); no tax engine, no currencies | **partial** | No claim for any country's tax rules |
| Selling: customers, quotations, sales orders, delivery, invoicing | Order management (README) | Nothing. No customers | **missing** | Needs inventory and FI |
| Buying: requisitions, purchase orders, receipts, returns | Order management (README) | Requisitions that convert to POs (0025), POs with approval policy and send-back, goods receipts and reversal, PO returns (0022), supplier master | **partial** | Missing: RFQ and quotes, contracts, price lists, supplier invoice match, landed cost |
| Stock: ledger, warehouses, transfers, reorder | Order management (README) | Append-only stock ledger, balances projection, reorder levels and alerts, units and conversions, transfers (0026) | **partial** | Missing: batches and serials, adjustments and counts, reservations, valuation (FIFO, moving average) |
| Manufacturing: BOM, work orders, capacity, subcontracting | Manufacturing (README) | Nothing | **missing** | Needs MM and CO |
| Asset management | Asset management (README) | Nothing | **missing** | Needs FI (depreciation) |
| Projects: tasks, timesheets, issues | Projects (README) | Nothing | **missing** | |
| Quality (inspections) | Offered *(unverified)* | Nothing | **missing** | |
| CRM (leads, opportunities) | Offered *(unverified)* | Nothing | **missing** | Not in the SAP-style map (ADR 0020); decide separately |
| Support / helpdesk | Offered *(unverified)* | Nothing | **missing** | Likely out of scope: an ERP need not include a helpdesk |
| HR and payroll (Frappe HRMS) | Separate app *(unverified detail)* | Nothing | **missing** | Payroll is jurisdiction-specific and comes last (ADR 0020) |
| Point of sale | Offered *(unverified)* | Nothing | **missing** | Needs SD, FI, offline strategy |
| Website / e-commerce | Offered *(unverified)* | Nothing | **different** | Out of scope. Integrate through API and webhooks instead |
| Maintenance | Offered *(unverified)* | Nothing | **missing** | Planned as `maintenance` (PM) |
| Regional compliance and localisation | Country apps and presets *(unverified detail)* | Nothing | **missing** | Needs local experts per country. See roadmap |
| Reports | Report builder and standard reports *(unverified)* | Stock balances, movements, lists, low-stock alerts | **partial** | No reporting layer yet |
| Print formats and PDFs | Customisable print formats *(unverified)* | Nothing | **missing** | |
| Workflow | Configurable workflow engine *(unverified)* | Approval policy: steps by amount or role, send-back, "My inbox" (migration 0021, ADR 0017) | **partial** | Approvals only, not a general state-machine designer |
| Customisation / no-code doctypes | Core idea of Frappe: user-defined doctypes *(unverified detail)* | Custom fields on suppliers, products, PO headers (ADR 0014). User-defined objects and in-process logic are deferred | **different** | Deliberate: typed Rust rules first, a sandbox later (Wasm) only if demanded |
| API | REST API from the framework (README) | Typed REST API with a committed OpenAPI contract (`contracts/openapi/atlas.json`), idempotency keys | **done** for the existing modules | |
| Webhooks and integration | Offered *(unverified detail)* | Signed webhooks, SSRF-safe, retry schedule, delivery log (ADR 0019) | **done** | |
| Apps ecosystem | Frappe apps and a marketplace *(unverified detail)* | Module manifests (ADR 0016), webhooks, API clients | **partial** | Design exists, no third-party modules, no marketplace |
| Deployment | Docker, Docker Compose, bench (README) | Docker Compose for dev. Rust API, worker and a Next web app | **partial** | No hosted offering, no upgrade tooling, no backup runbook |
| Roles and permissions | Role-based permissions *(unverified detail)* | Roles, permissions, department roles, role editing, company scope (ADR 0008) | **done** (small catalogue) | |
| Multi-company | Offered *(unverified)* | Companies per tenant, company-scoped documents (migration 0014) | **partial** | No inter-company or consolidation |
| Multi-language (i18n) | Translations in many languages *(unverified)* | None | **missing** | |
| Import / export, data migration | Data import tool *(unverified)* | None | **missing** | |
| Notifications, scheduled jobs | Offered *(unverified)* | Outbox and worker exist; low-stock alerts; no notification centre or user schedules | **partial** | |
| Mobile | Responsive UI and apps *(unverified)* | Web only | **missing** | |
| AI | Not a headline feature in the README | Designed only (ADR 0030, proposed) | **missing** | Planned differentiator |

## Where Atlas's design is stronger

These are choices already in the repository, not aspirations.

- **Database-enforced multi-tenancy.** Postgres row-level security on every tenant table, composite `(tenant_id, id)` foreign keys,
  and a tenant-isolation test (ADR 0001). A bug in application code cannot read another tenant's rows.
- **Typed rules in Rust.** Business rules and permission checks are compiled and tested, not configured scripts. Money and quantities
  are `NUMERIC` / `rust_decimal`.
- **Append-only ledgers corrected by reversal.** Stock movements are never edited; mistakes are reversed (ADR 0006).
- **Segregation of duties enforced twice**, in Rust and in the database (ADR 0004): the creator of an order cannot approve it.
- **Audit in the same transaction** as every state change, so there is no change without a record.
- **OpenAPI contract committed**, so clients and tool surfaces (including AI, ADR 0030) are generated, not hand-written.
- **Reliable events**: transactional outbox, at-least-once delivery, signed webhooks.
- **Permissive licence** (Apache-2.0) against ERPNext's GPL-3.0. Whether that is an advantage depends on the audience.

## Where Atlas is weaker

- **Breadth**: one and a half business areas against a dozen. This is the dominant fact.
- **No accounting.** An ERP without a general ledger is not an ERP to most buyers.
- **No localisation**, tax engines, statutory reports, or country partners.
- **No installed base**: no production mileage, no community, no consultants, no marketplace, no translations.
- **No import or migration tools**, so nobody can move onto it yet.
- **Customisation is narrower** by design: custom fields and approvals, not user-defined objects. Some ERPNext users will find Atlas
  too rigid until the later steps of ADR 0014.
- **No print formats, report builder, mobile app, POS.**

## Deliberately different

- No in-process user scripting for now (ADR 0014 defers a Wasm sandbox).
- No bundled website, e-commerce or helpdesk. Integrate them.
- Modules are Rust crates plus manifests, not user-created doctypes.
- AI is optional, proposal-only, and a client of the public API (ADR 0030).

## Maintenance

Update the Atlas column in the same pull request that ships a module. Resolve each *(unverified)* item against ERPNext's docs before
any external use of this comparison.
