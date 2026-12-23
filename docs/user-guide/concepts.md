# Concepts

**Who:** everyone, once. Ten minutes here saves a lot of "why is this greyed out".

## Organisation

Your **organisation** is your whole installation's customer: your people, your data, your settings. Organisations never see each
other: the database itself separates them (row-level security), not only the application. An organisation has its own address
(Administration > Organisation) where its people sign in.

## Company

An organisation has one or more **companies**, the legal entities that own books (Administration > Companies). Purchase orders,
warehouses, number sequences, fiscal years and ledgers belong to a company. Each company has one **base currency**; documents in
another currency carry an exchange rate and post in the base currency ([currencies](../user/currencies.md)).

## Roles and permissions

A **permission** is one allowed action, such as `purchase_order.approve`. A **role** is a named set of permissions, and people get
access through roles (Administration > Roles, Administration > Users).

Standard roles: `admin`, `approver`, `buyer`, `accountant`, `production_planner`, `sales_clerk`, `storekeeper` and `viewer`. They cannot
be edited; duplicate one to make your own. You can only give permissions you hold yourself. The interface hides what you cannot do;
the server decides what you may, so hiding is a convenience, not the protection.

## Approvals and segregation of duties

Several actions need a second person. The server enforces it, and it is not an option:

- the author of a purchase order or requisition does not approve it;
- a supplier invoice, a payment, a customer invoice, a receipt and a journal entry are posted by someone other than the person who
  entered them;
- a stock count is posted by someone other than the person who opened it;
- one person decides at most one step of an approval.

Who approves what is set under **Purchasing > Approval policy** or, for more control, **Administration > Workflows**
(see [Administration](administration.md)).

## Append-only ledgers and reversal

Stock movements, journal entries, goods receipts and the audit log are **append-only**: a row is never edited or deleted. To
correct a mistake you **reverse** it: Atlas keeps the original and adds an equal and opposite entry that points back to it.
Both stay visible, so anyone can see what happened. Posted journal entries also carry a hash chain that makes tampering
detectable (Administration > Ledger integrity). It makes no compliance claim for any country.

## Money and quantities

Amounts and quantities are exact decimals, never floating point. Rounding happens only where a rule says so (for example a
tax rounding mode).

## Fiscal years and periods

You can only post into an **open** fiscal period that covers the date. Closing a period stops further postings; reopening needs its
own permission and is recorded. See [Finance and period close](finance.md).

## Spaces and modules

A **space** (Buying, Selling, Warehouse, Accounting, Production, Controlling, Reports, Administration) is a work area; the
switcher in the top bar narrows the menu to it. A **module** is a part of Atlas an administrator can switch on or off for the
whole organisation (Administration > Modules). Turning one off hides it and deletes nothing.
