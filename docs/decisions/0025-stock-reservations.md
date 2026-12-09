# 0025: Stock reservations and issues

Status: accepted. Fourth step of MM completion in [0020](0020-sap-style-module-map.md). A reservation sets stock aside for a
named purpose; fulfilling it issues that stock out of the warehouse.

## Decision

- **Document.** `stock_reservations` (number `RS-000001` per company, product, warehouse, quantity in the product's unit, a
  required reference such as "Line 3 maintenance job", optional needed-by date, status, who created, who closed). Statuses:
  `active -> fulfilled | released`. Content is frozen once closed (database triggers).
- **Available = on hand - reserved.** `stock_balances` stays the physical truth. Active reservations are summed on read; there is
  no second balance to drift. The stock list gains `reserved` and `available`.
- **A reservation cannot over-commit.** Creating one locks the balance row and refuses (409) when the quantity exceeds what is
  available, so two people cannot both reserve the last pieces.
- **Fulfil = issue.** Fulfilling posts one negative `issue` movement (source `stock_reservation`) and closes the reservation, in
  one transaction. It needs `stock.issue`. Releasing needs only `stock.reserve` and posts nothing.
- **Reserved stock is protected from other outgoing movements.** A transfer that would leave a warehouse with less than is
  reserved there is refused (409). A stock count is the physical truth and is not refused; it can leave `available` negative,
  which the stock list shows, and the reservation must then be released or topped up by a person.
- **Permissions.** `stock.reserve` (create and release) and `stock.issue` (fulfil) for the storekeeper; both belong to inventory
  through the `stock` prefix. Reading needs `stock.read`.
- **Events.** The issue movement emits the existing `stock.moved`. No new public webhook event.

## Not in this version

Reservations against purchase orders or sales orders (there is no demand document to link yet; the reference is free text),
partial fulfilment, expiry, and reserving by batch or location.
