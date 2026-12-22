# 0015: Accounts payable (supplier invoices, three-way match, payments)

Status: **built on the Finance foundation ([0013](0013-finance-domain-review.md)) at the product owner's instruction; no accounting
professional has reviewed the posting rules; Atlas makes NO compliance claim for any country's accounting or tax rules.** The
review gate named in 0024 for accounts payable is still _pending_.

## What it does

- **Supplier invoice** (draft, posted, cancelled) entered against an approved purchase order. Two numbers: the supplier's own
  (unique per supplier) and an internal per-company `SI-000001` from `next_number`. Tax per line is the order line's rate applied to
  the invoiced amount, carried as data; there is no tax accounting.
- **Three-way match** at posting: invoiced quantity (plus earlier posted invoices for the same order line) must not exceed received
  or ordered quantity, and the invoiced unit price must be within the tolerance of the ordered price. The tolerance is one
  percentage per tenant (`finance_ap_settings`, default 0, set with `finance.settings`). A failed match blocks posting (409). A user
  holding `supplier_invoice.override_match` (admin only by default) may post anyway with a written reason; the reason and the issues
  are stored on the invoice and in the audit log. A reason from someone without the permission is a 403.
- **Posting** writes and posts a journal entry in the same transaction: debit goods-received-not-invoiced (GRNI) for the part of the
  invoice covered by received, not yet invoiced quantity; debit purchase expense for the rest and the tax; credit accounts payable.
  Accounts come from `finance_account_settings` (per company: payable, GRNI, expense, bank). Posting refuses while one is unset.
- **Payments** (draft, posted): full or partial allocations to posted invoices of one supplier and currency; the open balance is
  checked under a row lock at entry and again at posting. Posting writes debit payable, credit bank.
- **Reports**: open items with aging buckets by due date (current, 1-30, 31-60, 61+) and a supplier statement with a running balance.
- **Cancel by reversal**: a posted invoice with no posted payment can be cancelled; a linked reversing entry is posted and the invoice
  is marked cancelled. Nothing is deleted or edited.

## Decisions

1. **Modules talk through explicit interfaces (0020).** Finance never reads procurement tables. The API layer reads the order and its
   receipts through the procurement crate and passes plain `PoFacts` into finance. Received quantity is converted to the order line's
   unit. The invoice stores only a foreign key to the order.
2. **Segregation of duties.** The entering user cannot post an invoice or a payment. The journal table already forbids a poster who
   created the entry, so the subledger writes the entry in the name of the person who entered the document and a different person
   posts it. Cancelling is written in the name of the person who posted and must be done by someone else.
3. **No GRNI posting at goods receipt yet.** Receipts still post no journal (0024 item 4). Debiting GRNI at invoice time therefore
   leaves a GRNI debit until a receipt-side posting exists; this is the main open accounting question below.
4. **Tolerance is a percentage** applied to quantity and price alike; an absolute amount per line is not supported.
5. **The journal entry link lives on the invoice** (`journal_entry_id`, `cancel_entry_id`). Journal entries have no source columns yet.

## Known limits (needs a named reviewer)

- GRNI semantics (item 3), expense versus inventory capitalisation, price variance accounts, and where tax is booked.
- No multi-currency: the invoice, payment and entry share the order's currency. No prepayments, credit notes, debit notes, discounts,
  withholding, payment runs, bank reconciliation or reminders.
- A draft invoice or payment cannot be edited or discarded; it stays a draft. A cancelled invoice keeps its supplier number reserved.
- The match uses the receipt quantities read just before posting; a receipt reversal in the same instant is not locked against.
- Statements and aging use invoice and due dates, not the posting period.

## Review record

Reviewer: _none yet_. Date: _none yet_. Decision: built for the product owner without accounting review.
