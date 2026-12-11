# 0045: Reporting layer (dataset catalogue, report engine, saved reports)

Status: accepted. Implements the foundation of product-plan item E3. Pivot tables, role dashboards and scheduled delivery are
left as follow-ups below.

## Decision

- **Named datasets, never SQL from users.** A fixed catalogue in Rust (`atlas_administration::reports`) declares seven
  datasets: `purchase_orders`, `supplier_invoices`, `sales_orders`, `customer_invoices`, `stock_movements`, `journal_lines`
  and `production_orders`. Each lists its `FROM`/`JOIN` text, its **dimensions** (group-by columns), **measures** (aggregates),
  **filters** and the **read permission** it needs (`purchase_order.read`, `finance.read` for supplier invoices and journal lines, `sales_order.read`,
  `customer_invoice.read`, `stock.read`, `production_order.read`).
- **Allow-listing, not escaping.** A request names dimensions, measures, filters and sort keys. Each name is looked up in the
  dataset's static lists; the SQL text comes only from those lists. Filter values are never put in the SQL text: they are
  parsed (dates, UUIDs, enumerated options checked against the declared list) and sent as bound parameters. An unknown name
  is a 422, so an injection attempt in a dimension name is refused before any SQL is built.
- **Safe execution.** Every run happens inside `begin_tenant` (RLS), in a read-only transaction that is rolled back, with
  `statement_timeout` of 8 seconds, at most 3 dimensions, 6 measures, 10 filters and 1000 rows (default 200; one extra row is
  fetched to tell the caller the result was cut). A `company_id` filter is offered on every dataset; the tenant boundary is RLS.
  There is no per-user company restriction in the permission model yet, so company scope is a filter, not an access rule.
- **Permissions.** Running needs `report.read` plus the dataset's own read permission; the dataset list shows only what the
  caller may run. A shared saved report never widens access: the viewer needs the dataset permission to run it.
  `report.read` joins every `*.read` role through the standard `@read` seed; `report.write` (save, share, delete) goes to
  every standard role except `viewer` (admin has `*`).
- **Numbers.** Sums and averages are computed in Postgres `numeric` and returned as strings, so no float touches money or
  quantities. Counts are returned as strings too; the browser formats them. Mixed currencies are not converted: use the
  `currency` dimension (the same rule as the aging reports).
- **Saved reports.** Table `saved_reports` (owner, name, dataset, definition JSON, chart type, shared flag) with RLS and
  composite FKs; a name is unique per owner. The owner edits and deletes; others see it only when shared. The definition is
  validated against the catalogue when saved. Saves, edits, shares and deletes write an audit entry in the same transaction.
  `report_pins` (tenant, user, report) is a small per-user table: a pinned report becomes a tile on that user's Home.
- **Examples.** Six prebuilt definitions ship in the catalogue response (PO spend by supplier and month, open sales orders by
  customer, stock movements by warehouse, journal lines by account, invoice aging buckets, production orders by status). They
  are data, not rows; a user opens one and saves a copy.
- **No new dependency.** Charts use `components/charts.tsx`; CSV uses `lib/csv.ts` (`csvCell` guards formula injection).

## Limits and follow-ups

- Purchase-order and sales-order datasets are at line grain (their totals live on lines); `orders` counts distinct orders.
- No joins chosen by the user, no calculated fields, no pivot, no scheduled e-mail. Dashboards per role build on pins later.
- Aging buckets use the database date at run time (as the aging screens do), not a chosen as-of date.
