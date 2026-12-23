# Quote to cash

**Who:** sales staff quote, confirm and deliver; the storekeeper may deliver; an accountant posts invoices and receipts (a second
person from whoever entered them).

The chain: Quotation, Sales order, Delivery, Customer invoice, Receipt, Ledger.

## Before you start

A customer (**Master data > Customers > Add customer**: code, name, payment terms in days, optional credit limit), a product, stock
in a warehouse, and the finance settings ([Finance](finance.md)).

## Quotation

**Sales > Quotations > New quotation**: pick the customer and add lines. Then **Mark as sent** (a sent quotation is frozen).
When the customer answers choose **Customer accepted**, **Customer rejected** or **Mark expired**. From an accepted one choose
**Make sales order**; the order links back to it, and **Open sales order** goes there.

## Sales order

Create one directly (**Sales > Sales orders > New sales order**) or from a quotation. Choose **Confirm order**. If the customer has a credit limit and
the order would exceed it, confirming is refused; someone with the permission can choose **Confirm over the credit limit**, which
is recorded. **Cancel order** stops one that will not go ahead.

## Delivery

On the confirmed order choose **Deliver** for what is ready, in part or in full. Each delivery takes the stock out of a warehouse
and appears under **Sales > Deliveries**. **Reverse delivery** undoes a mistake and puts the stock back.

## Customer invoice

On the order choose **Create invoice**, or use **Finance > Customer invoices > New invoice**. An invoice bills delivered
quantities only, in full or in part. It is a draft until someone **other than the person who entered it** chooses **Post**, which
writes the journal entry (receivable against revenue, plus tax). **Void invoice** reverses a posted one and issues a credit
note number. **Print** and **Email** are on the invoice ([E-mail and signatures](email-and-signatures.md)).

## Receipt

**Finance > Receipts**: pick the customer and invoice, choose **Collect in full** (or enter a part amount), then
**Save draft receipt**. A second person chooses **Post** (bank against receivable). More than the invoice has open is refused.

## Follow up

- **Finance > Receivables aging**: open invoices by days past due (current, 1-30, 31-60, 61 or more).
- **Finance > Customer statement**: one customer's account, one currency at a time.

## Common mistakes

- **Delivering before confirming.** Deliver from a confirmed order.
- **Invoicing more than was delivered.** The form shows delivered and invoiced quantities per line.
- **Posting your own invoice or receipt.** A second person must.
- **Expecting returns.** Sales returns are not built; void the invoice and reverse the delivery.
