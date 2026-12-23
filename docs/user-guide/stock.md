# Stock

**Who:** storekeepers and planners. Counts are posted by a second person.

Atlas keeps stock as an **append-only movement ledger**: every receipt, issue, transfer and count adjustment is a row, and the
balance is their sum. Nothing is edited; a mistake is reversed.

## See what you hold

- **Inventory > Stock**: tabs **Balances**, **Movement history** and **Reorder levels**.
- **Inventory > Warehouse overview**: per warehouse, products held, on hand, reserved, available, and how many are below reorder level.
- **Inventory > Movement ledger**: every movement of one product, oldest first, with the balance after each. Filters hide rows but
  never change the balances; **Export** saves a CSV.
- **Inventory > Valuation**: the value of stock (moving average). It needs the finance settings and is a first slice (see
  [Finance](finance.md)).

![The movement ledger of one product](img/stock-ledger.jpg)

## Warehouses

**Inventory > Warehouses > Add warehouse**: a code and a name. A warehouse belongs to one company.

## Transfers

**Inventory > Transfers > New transfer**: from warehouse, to warehouse (both of the same company), lines with quantities and
a reason, then **Post transfer**. It posts at once and cannot be edited; to correct it, move the stock back.

## Counts

1. **Inventory > Counts > New count**: choose the warehouse and a reason (for example cycle count), then **Open count**.
2. Enter what is on the shelf for each product and **Save counts**.
3. A **different person** chooses **Post differences**, which writes an adjustment movement for each difference.
**Cancel count** discards one that should not be posted.

## Reservations

**Inventory > Reservations > New reservation**: product, warehouse, quantity, what it is for and when it is needed. **Issue** takes
the reserved stock out of the warehouse; **Release** frees it again. Reserved stock is not available to others.

## Reorder levels and alerts

On **Inventory > Stock > Reorder levels**, set a level per product and warehouse. When stock falls to it, an alert is raised
(it needs the background worker to be running).

## Common mistakes

- **Moving stock between companies.** A transfer is between warehouses of one company.
- **Posting your own count.** The count must be posted by someone else.
- **Looking for "Edit" on a movement.** There is none by design; reverse the receipt, delivery or count that caused it.
- **Expecting values on the overview.** It has quantities only; values are under Valuation.
