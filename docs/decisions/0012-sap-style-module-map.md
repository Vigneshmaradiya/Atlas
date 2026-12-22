# 0012: Business modules, mapped to SAP's, and the order to build them

Status: proposed. Clarifies what "module" means in this product. Builds on the module manifest idea (navigation, routes, permissions, per-organisation enablement) and
the blueprint's section 5 (which domains exist). It does not start any new domain by itself.

## What a module is

The word has two meanings in this repository, and only one is the goal.

- **Switch** (exists): the Administration > Modules page. It turns a module on or off for an organisation. It is plumbing, not a business area.
- **Business module** (the goal): a business area people work in, like SAP's MM, FI or PM. Each is a Rust domain crate, its tables,
  its permissions and roles, its screens under `apps/web/src/modules/<id>/`, and its events. The switch decides who gets it.

## The map

SAP products are named by area. Atlas names the same areas, builds them one at a time, and says plainly how far each goes.

| SAP area | Atlas module | Today | Gaps against what MM-style users expect | Needs first |
| --- | --- | --- | --- | --- |
| MM purchasing | `procurement` | Purchase orders, approval policy with steps and send-back, goods receipts and reversal, supplier master, custom fields | Purchase requisitions, RFQ and quotes, contracts and price lists, supplier invoice verification (three-way match), returns to supplier | Invoice verification needs FI |
| MM inventory | `inventory` | Append-only stock ledger, balances, reorder levels and alerts, units of measure | Stock transfers between warehouses, adjustments and physical inventory counts, reservations, batches and serial numbers, valuation (moving average, FIFO) | Valuation needs FI |
| MD master data | `master-data` | Products, suppliers, units and conversions, custom fields | Customers, product categories, addresses, price conditions | Customers come with SD |
| FI financial accounting | `finance` (new) | Nothing | Chart of accounts, fiscal years and periods, journals and posting and reversal, accounts payable (supplier invoices, payments), accounts receivable, tax codes, bank reconciliation | A domain-review ADR with an accounting reviewer, before any code |
| CO controlling | `controlling` (new) | Nothing | Cost centres, profit centres, internal orders, allocation, product costing | FI |
| SD sales and distribution | `sales` (new) | Nothing | Customers, quotations, sales orders, delivery (stock issue), billing (receivable invoice), returns | MM inventory, FI |
| PP production planning | `manufacturing` (new) | Nothing | Bills of materials, work centres, routings, production orders, material backflush, capacity | MM, CO |
| PM plant maintenance | `maintenance` (new) | Nothing | Equipment and functional locations, notifications, maintenance orders, preventive plans, spare-part reservations, cost to CO | MM, CO |
| HCM human capital | `hr` (new) | Nothing | Employees, organisation structure, leave, attendance. Payroll is jurisdiction-specific and comes last | Its own domain review |
| QM, WM, PS, logistics | later | Nothing | Inspection plans, warehouse bins and tasks, projects and costs, dispatch and carriers | MM, SD |
| Basis (technical platform) | `platform` | Tenancy, identity, roles, audit, outbox, custom fields, webhooks, modules switch, approvals | Workflow designer, import and export, scheduled jobs, notifications | None |
| SAP HANA | Not a module | PostgreSQL | HANA is SAP's database and analytics engine, not a business module. The Atlas counterpart is a **reporting layer**: read models and views over the ledgers, dashboards, and later forecasting. It is planned as its own step after FI and SD, so reports can span them | FI, SD |

## Build order (recommended)

1. **MM completion**, inside the domains that exist: purchase requisitions, stock transfers, adjustments and counts, reservations. No new domain
   and no accounting dependence, so it can start now.
2. **FI foundation**, after its domain-review ADR: chart of accounts, periods, journals, supplier invoices and payments (AP), automatic
   postings from goods receipts (goods received / invoice received clearing). This is the largest risk (see the blueprint's note on
   correctness) and everything below depends on it.
3. **SD**, then **CO**, then **PP** and **PM**, then **HCM**. SD and CO can overlap once FI posts reliably.
4. **Reporting layer** (the HANA role), growing with each module instead of at the end.

## Rules that apply to every new module

- A **domain-review ADR** first, written with the domain's rules (for FI: posting, reversal, periods; for SD: pricing, delivery and billing documents).
  No compliance claim for any country's accounting, tax or payroll rules until implemented, tested and reviewed by someone qualified.
- A **domain crate** with its own tables, tenant RLS, composite `(tenant_id, id)` keys, append-only ledgers corrected by reversal, and audit entries in
  the same transaction as the change. Money and quantities are `NUMERIC` / `rust_decimal`.
- Modules talk through **events and explicit application interfaces**, never by reading each other's tables. Postings that must be atomic with a
  document stay in one transaction (for example a goods receipt and its stock movement already do).
- A **manifest**: navigation, routes, permissions, per-organisation enablement, and the extension points of ADR 0009 (custom fields,
  columns, object-page sections) and webhooks (ADR 0011) from day one.
- **Roles by department** ship with the module (buyer, storekeeper, accountant, sales clerk, planner, maintenance planner).
- The Modules switch page lists each business module with what it covers, so an organisation sees what exists and what is coming.

## Decision needed from the product owner

The order above is a recommendation. Changing it is cheap while nothing is built. In particular: whether FI comes before completing MM, or
whether the first new domain should be SD or PM for a specific customer. Until told otherwise, work continues with step 1.
