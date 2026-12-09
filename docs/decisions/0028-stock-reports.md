# 0028: Stock reports (ledger with running balance, overview by warehouse)

Status: accepted. Part of MM inventory in [0020](0020-sap-style-module-map.md). Read-only: no tables, no migration, no audit entries.

## Decision

- **Stock ledger.** `GET /stock/ledger?product_id=...` (required) with optional `warehouse_id`, `from`, `to` (UTC days, inclusive),
  `movement_type`, `limit`, `offset`. Rows are oldest first, each with `balance`, the stock after that movement. The balance is a
  window sum over the product's whole history (of the chosen warehouse, or all), and the date and type filters apply afterwards,
  so a filtered view still shows true balances. `opening_balance` is the stock before `from`. The existing `/stock/movements`
  (newest first, no running balance) stays as is.
- **CSV export** is built in the browser from the pages of this endpoint (200 a page), like the other grids. The server has no
  export endpoint.
- **Overview.** `GET /stock/overview`: one row per active warehouse with products held, `on_hand`, `reserved` (active
  reservations), `available = on_hand - reserved`, and `below_reorder` (active products at or below their reorder level, the same
  rule as `/stock/low`). Quantities are summed across products, so with mixed units they count units, not weight or volume.
- **Permissions.** Both need `stock.read`. Tenant data goes through `begin_tenant`, so RLS applies.

## Not in this version

Valuation (needs FI), per-company filtering of the overview, a server-side CSV endpoint, and a product search beyond the dropdown.
