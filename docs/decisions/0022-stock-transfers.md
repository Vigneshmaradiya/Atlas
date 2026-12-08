# 0022: Stock transfers

Status: accepted. Second step of MM completion in [0020](0020-sap-style-module-map.md). A transfer moves stock from one warehouse to
another of the same company.

## Decision

- **A transfer is a posted document.** `stock_transfers` (number `ST-000001` per company, from and to warehouse, notes, who and when)
  and `stock_transfer_lines` (product, quantity in the product's own unit). There is no draft: creating it posts it, in one
  transaction, and it can never be edited or deleted (database triggers, like goods receipts).
- **Same company only.** Both warehouses must belong to the transfer's company, enforced by composite foreign keys. Moving stock
  between companies is an intercompany sale with its own accounting; it waits for the Finance review ([0020](0020-sap-style-module-map.md)).
- **The ledger gets two signed `transfer` movements per line**, minus at the source and plus at the destination, with source
  `stock_transfer`. Stock cannot go negative: a transfer that would empty a warehouse below zero is refused whole, nothing posted.
- **No in-transit stage in this version.** Goods leave and arrive in the same instant. Goods in transit (a third state with its own
  balance) is a named follow-up for tenants whose warehouses are days apart.
- **Corrections are a transfer back**, not an edit: the ledger is append-only.
- **Lock order.** Movements are posted sorted by (product, warehouse), so two opposite transfers cannot deadlock on balance rows.
- **Permission** `stock.transfer` (storekeeper; admin has `*`); it belongs to the inventory module through the `stock` prefix.
  Reading transfers needs `stock.read`.
- **Events.** Each posting already emits `stock.moved` (low-stock checks keep working). No new public webhook event.

## Not in this version

In-transit stock, partial receipt at the destination, transfers between companies, transfer requests that need approval.
