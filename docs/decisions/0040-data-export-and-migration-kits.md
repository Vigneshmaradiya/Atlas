# 0040: Data export and migration kits

Status: accepted. Plan packages D1 (more import entities) and D2 (export), building on ADR 0033.

## Decision

### Imports (D1)

- The import engine in `atlas_master_data::imports` becomes generic over an `Importer` trait (name, write permission,
  optional custom-field entity, how rows group into units, key/exists check, create). The four master-data entities
  implement it as before. New kinds that need finance, stock or manufacturing implement it in a new crate,
  `atlas-data-exchange` (master-data cannot depend on those crates). Validate, all-or-nothing commit, per-row savepoints,
  skip-existing, history and the `import.completed` audit entry are therefore shared, not copied.
- New kinds, each needing `import.run` plus the permission shown:
  - `accounts` (`account.write`): company, code, name, account_type, postable, parent_code, requires_cost_centre.
    A parent must be a header account listed earlier. Goes through `create_account`.
  - `cost-centres` (`cost_centre.write`): company, code, name, parent_code. Goes through `create_cost_centre`.
  - `opening-stock` (`stock.post_count`): warehouse_code, product_sku, quantity, as_of, unit_cost (optional). Posts through
    `inventory::post_with` as a movement of type `opening` dated `as_of` (midnight UTC). A row is refused when a closed
    fiscal period covers the date, when the product or warehouse is unknown or inactive, or when the pair already has an
    opening movement (a conflict, so a second import cannot double the stock).
  - `boms` (`bom.write`): one row per component; rows with the same product_sku are one BOM (the engine merges them into one
    unit, issues name the source row). Goes through `create_bom`. A product that already has a BOM is a conflict.
  - `opening-balances` (`journal.write`): the whole file is ONE journal entry (account_code, debit, credit, optional cost
    centre and description; date, company and currency from the first row that has them). Refused unless debits equal
    credits. Goes through `journal::create`. The entry is a DRAFT: the segregation-of-duties rule (the creator cannot post)
    still holds, so a second person posts it. A second import is a conflict while a non-reversed entry with the memo
    "Opening balances" exists.
- Company is chosen by name in a `company` column; it may be left empty when the tenant has exactly one company.
- Migration 0044: the `imports.entity` check accepts the new names; `stock_movements.movement_type` accepts `opening`;
  `stock_movements.unit_cost` (nullable, >= 0) records the opening cost. The stock ledger stays append-only.
- Each kind has a downloadable template and in-page help text on the import page.

### Exports (D2)

- `GET /exports` lists the exports the caller may run; `GET /exports/{entity}?from=&to=` returns one CSV: suppliers,
  customers, products, purchase-orders (one row per line), sales-orders, stock-balances, stock-movements, journal-lines,
  supplier-invoices. The permission is the list's own read permission (tenant scope); there is no new permission.
- The date filters apply to a documented date field per export (order date, entry date, movement date, created date ...).
- At most 50000 rows. Beyond that the request is refused with a validation error telling the caller to narrow the dates;
  the file is built in memory, so a cap is the simple bound (streaming is a later step).
- Cells are made injection-safe on the server with the same rule as `csvCell` in the web app: text starting with `=`, `+`,
  `@`, tab or CR, or `-` unless it is a plain negative number, gets a leading apostrophe.
- Every export writes one `export.completed` audit entry (entity, row count, dates) in the same transaction as the read.
  No history table: the audit log is the history.
- Web: Administration > Data lists the exports with a date range. The grids that already have the client-side Export button
  keep it (current search and columns); the server export is the complete, audited one.

## Consequences

- Opening balances cannot be posted by the importing user alone. That is deliberate (ADR 0024) and shown in the help text.
- Opening stock stores the unit cost but nothing values stock from it yet.
- XLSX export, scheduled exports, price lists and ERPNext/SAP kits stay out of scope (plan D2 rest, D3, D4).
