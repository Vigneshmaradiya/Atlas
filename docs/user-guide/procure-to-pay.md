# Procure to pay

**Who:** a buyer raises, an approver approves, a storekeeper receives, an accountant enters the invoice, and a second accountant
posts it and pays.

The chain: Requisition, Purchase order, Goods receipt, Supplier invoice (three-way match), Payment, Ledger.

## Before you start

- A supplier: **Purchasing > Suppliers > Add supplier** (a code and a name; e-mail and phone are optional).
- A product: **Master data > Products > Add product** (SKU, name, unit).
- A warehouse: **Inventory > Warehouses**. The setup wizard makes one for stock-holding packs.
- For invoices and payments: **Finance > Finance settings** ([Finance](finance.md)).

## Requisition (optional)

An internal request to buy. **Purchasing > Requisitions > New requisition**, describe the need, enter quantities and an estimated
amount, save, then **Submit for approval**. Someone else chooses **Approve** (or **Reject**). Above an amount set in
**Purchasing > Approval policy**, two different approvers are needed. When approved, choose **Convert to purchase order**.

## Purchase order

1. **Purchasing > Purchase orders > New purchase order**. Pick the supplier and the warehouse, then **Add line** for each product
   with quantity, unit price and tax.
2. Create the draft. A draft can be edited (**Edit**).
3. Someone other than the author opens it and chooses **Approve**, or **Send back** with a reason, which returns it to the author.
   Approvers also find waiting orders under **Purchasing > My inbox**.
4. Only an approved order can receive goods and be invoiced. **Cancel order** stops one that should not go ahead.

What to expect: the order shows its approvals (who decided, when). If an active workflow exists for purchase orders
(Administration > Workflows) it decides the approval steps instead of the approval policy.

## Receive the goods

On the approved order, open the **Receiving** tab, enter the quantity that arrived for each line (leave a line empty if nothing
arrived) and choose **Receive**. Partial receipts are normal: the order shows what is still left.
Stock appears in the warehouse and a posting is written to the ledger. A wrong receipt is undone with **Reverse** on that receipt; the
original stays and a counter-entry is added.

## Supplier invoice and three-way match

1. **Finance > Supplier invoices > New invoice**. Choose the approved order, check quantities and prices against what
   the supplier billed, and save the draft.
2. The invoice page shows the **Three-way match**: order, receipt and invoice compared line by line, within the tolerance set in
   Finance settings. If they do not match, posting needs a reason.
3. A **second person** opens the draft and chooses **Post**. This writes the journal entry.

## Pay

**Finance > Payments**: pick the supplier and the posted invoice and choose **Pay in full** (or enter a part amount), then
**Save draft payment**. A second person chooses **Post** on the payment. **Finance > Payables aging** shows what is still open and
how overdue it is.

## Common mistakes

- **"Approve" is missing.** You wrote the order, or you lack the approval permission. Ask someone else.
- **Posting is refused.** Check Finance settings (payable, GRNI, expense and bank accounts) and that a fiscal period covering today
  is open.
- **Receiving more than ordered.** The quantity left is shown beside each line.
- **Editing a receipt.** Receipts cannot be edited. Reverse and receive again.
- **Foreign-currency orders.** The rate is taken from **Administration > Currencies**; add the day's rate first.
