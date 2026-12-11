# 0038: Accounts receivable (customer invoices, receipts, order-to-cash close)

Status: **accepted for the foundation slice by the product owner's instruction; no accountant has reviewed the posting rules;
Atlas makes NO compliance claim for any country's accounting, invoicing or tax rules.** The review gate named in
[0032](0032-sales-domain-review.md) (item 12: billing, receivable invoice, ledger posting, receipts, ageing) is still _pending_.
This ADR is jurisdiction-neutral: numbering, invoice content, rounding and tax treatment are placeholders, not statutory.

## What it does

- **Customer invoice** (`draft -> posted -> void`) created from a sales order's deliveries: each line is one delivery line (a
  delivery plus an order line), and the quantity invoiced may be anything up to what was delivered and not yet invoiced
  (partial invoicing). Reversed deliveries count as not delivered. Drafts count as invoiced so nothing is billed twice; a void
  invoice releases its quantities. The unit price is the order line's price; it cannot be changed on the invoice.
- **Payment state** is derived, never stored: a posted invoice is `unpaid`, `partially_paid` or `paid` from posted receipt
  allocations. `void` is the stored status of an invoice cancelled by reversal.
- **Posting** writes and posts a journal entry in the same transaction: debit receivables for the total, credit revenue for the
  total. Accounts come from `finance_account_settings` (new columns `receivable_account_id`, `revenue_account_id`; the existing
  `bank_account_id` is reused). Posting refuses (409) while one is unset. The entry is written in the name of the person who entered
  the invoice and a different person posts it (the journal table already forbids self-posting), as in [0031](0031-accounts-payable.md).
- **Customer receipts** (`draft -> posted`): allocations to posted invoices of one customer, company and currency; partial is fine;
  an allocation above the invoice's open balance is refused (409), checked under a row lock at entry and again at posting, so
  overpayment and unapplied cash cannot exist. Posting writes debit bank, credit receivables.
- **Void by reversal**: a posted invoice with no posted receipt can be voided; a linked reversing entry is posted and the invoice
  is marked void. The voider must differ from the poster. Nothing is deleted or edited.
- **Reports**: AR aging (current, 1-30, 31-60, 61+ days past due) and a customer statement with a running balance.
- **Links**: the invoice stores the sales order and the delivery of each line. `GET /sales-orders/{id}/billing` returns, per
  delivery line, delivered, invoiced and remaining quantity plus the order's invoices, so the order and delivery pages show an
  invoicing roll-up (`not invoiced`, `partly invoiced`, `invoiced`) and prefill the invoice form. A small shared web component,
  _Related documents_, shows predecessor and successor links on order, delivery and invoice.

## Decisions

1. **Where it lives: a module `ar` inside the finance crate**, not a new crate or the sales crate. Receivables post journal
   entries and share the account mapping, numbering, period and segregation rules with payables; a new crate would need `pub(crate)`
   journal internals exposed. Sales must stay free of ledger code and finance must not depend on sales, so no crate cycle exists.
2. **Finance never reads sales logic (0020).** The API layer reads the order and its non-reversed deliveries through the sales
   crate and passes plain `SoFacts` into finance, like AP's `PoFacts`. Finance stores foreign keys to the order, the deliveries and the
   order lines and joins `customers` for names and nothing else. `sales` gets no dependency on finance.
3. **Tax is one optional rate per invoice line**, stored explicitly (`tax_rate`, percent, 0-100, 2 decimals) with the computed
   `tax_amount`. There is no tax engine: no tax codes, jurisdictions, inclusive pricing, rounding rules or tax-payable account.
   Posting credits revenue for the whole total including tax. This is wrong for any real tax regime and is a listed follow-up.
4. **Currency** is the order's; one currency per invoice, receipt and entry. No conversion.
5. **Segregation of duties** as in 0031: the entering user cannot post an invoice or receipt; the poster cannot void. Receipts add
   one permission beyond the brief, `receipt.post`, because the journal's self-posting rule makes one-step receipts impossible.
6. **Due date** defaults to the invoice date plus the customer's payment terms in days.
7. **Append-only**: invoices and receipts are never deleted; column-level grants and a status trigger keep content immutable after
   posting; correction is by void, then a new invoice.

## Known limits (needs a named reviewer)

- No tax accounting (item 3), no credit notes, discounts, returns, prepayments, advances, unapplied cash, write-offs, dunning,
  interest, bank reconciliation, e-invoicing or statutory numbering. Revenue is recognised at invoice posting, not delivery; no cost
  of goods entry is made at delivery (stock still posts no journals, see 0024).
- Reversing a delivery that is already on a posted invoice is not blocked (sales cannot see finance); the invoice stays and an
  accountant must void it. A draft that exceeds delivered after such a reversal is refused at posting.
- A draft invoice or receipt cannot be edited or discarded. Statements and aging use invoice and due dates, not the posting period.
- Customer credit limits in sales still ignore unpaid invoices ([0032](0032-sales-domain-review.md) item 6).

## Follow-ups

Tax codes and a tax-payable account; credit notes; customer-credit exposure using open receivables; goods-issue (COGS) posting;
reuse of the _Related documents_ component on purchase orders and supplier invoices.

## Review record

Reviewer: _none yet_. Date: _none yet_. Decision: built for the product owner without accounting review.

## Update

Coded tax is now booked separately (tax payable per code) by [0043](0043-tax-engine.md); an ad-hoc per-line rate still stays inside revenue.
