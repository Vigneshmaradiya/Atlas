# 0033: Guided CSV import for master data

Status: accepted. First slice of roadmap item X1 (data migration from CSV).

## Decision

- Suppliers, products, customers and unit conversions can be imported from CSV. The browser parses the file and maps columns to
  Atlas field names; the server receives JSON rows (`POST /imports/{entity}/validate` and `POST /imports/{entity}`), at most 5000 rows.
- The server never has its own copy of the rules. Each row is replayed through the existing domain create function
  (`create_supplier`, `create_product`, `customers::create`, `create_unit_conversion`) inside one tenant transaction, so field
  validation, custom-field rules and the per-record audit entries are exactly those of adding a record by hand.
- Each row runs in a savepoint so a failing row is reported without aborting the rest. **Validate** rolls the whole transaction back.
  **Commit** keeps it only if no row has an issue (all or nothing); otherwise it rolls back and the response has `committed: false`
  with the per-row issues.
- Idempotency is by code (supplier/customer code, product SKU, unit pair). A code that exists is a `conflict` issue; with
  `skip_existing` it is skipped and counted. A code repeated inside the file is a conflict too.
- Permissions: `import.run` plus the entity's own write permission (`supplier.write`, `customer.write`, `product.write`).
  `import.run` is granted to the admin role only.
- Table `imports` (migration 0036, RLS, composite FK to users) records who, when, entity, counts and status (`completed`, or
  `rejected` when nothing was written). A completed import writes one extra `import.completed` audit entry with the row count,
  in the same transaction. Rejected attempts are recorded in a second transaction after the rollback.
- Custom fields are imported through columns named `ext.<key>`.
- The web page (Administration > Data import) walks: choose data, paste or upload, map columns, check (per-row error table), import,
  history. Templates are generated in the browser.

## Consequences

- A large import holds one transaction; the 5000-row cap bounds it. Bigger loads need chunking, which breaks all-or-nothing, so it is
  deliberately not offered.
- Rows are checked one by one, so a dry run costs about as much as the import.
- Updating existing records, open items, balances and SAP/ERPNext extractors are out of scope (roadmap X2, X3).
