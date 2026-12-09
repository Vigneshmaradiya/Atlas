# 0024: Finance (FI) domain review

Status: **proposed: needs accounting review and product-owner sign-off.** Nothing here is built, and no finance code, table or
permission may be added until a person with accounting knowledge has answered the open questions below and this status is changed
to accepted. This is the gate [0020](0020-sap-style-module-map.md) requires before Finance.

## Why Finance is different

Everything built so far can be corrected by a later document. Finance is where mistakes become legal records: a posted journal
entry is evidence for auditors and tax authorities, and its rules differ by country. A wrong guess here costs a customer a failed
audit, so this ADR proposes a shape and lists what must be decided by someone qualified, rather than deciding it.

## Proposed shape (for review, not a decision)

1. **Double-entry journal, append-only.** `journal_entries` and `journal_lines` (debit and credit, `NUMERIC`, same currency per
   entry), with the rule that an entry's debits equal its credits enforced by the database. Corrections are reversing entries,
   never edits, as already done for stock.
2. **Chart of accounts per company**, with an account type (asset, liability, equity, income, expense) and a posting flag, so a
   header account cannot be posted to.
3. **Fiscal periods per company** that can be open or closed. A closed period refuses new postings; reopening is a privileged,
   audited action.
4. **Subledgers feed the journal, not the other way round.** Procurement and inventory events (goods receipt, receipt reversal,
   stock adjustment, supplier invoice) become journal entries through one posting service, in the same transaction as the document,
   using the outbox pattern only where a delay is acceptable. The source document id is stored on the entry.
5. **Accounts payable** starts as supplier invoices matched to purchase orders and receipts (three-way match), producing the
   payable and the goods-received-not-invoiced clearing.
6. **Multi-currency** with the rate stored on each entry (never recomputed), and revaluation as an explicit period-end run.
7. **Tax** as data (rates, accounts), not code, and out of scope for the first slice beyond carrying the rate already on order lines.

## Open questions that block acceptance

1. Which countries and tax regimes must the first customers be correct for (India GST? EU VAT? US sales tax)? Rules for invoice
   numbering, e-invoicing and mandatory reports differ and shape the data model.
2. Is a standard chart of accounts shipped as a template, and whose? Who maintains it when regulations change?
3. How is stock valued (moving average, FIFO, standard cost)? Today the ledger holds quantities only. Valuation must exist before
   inventory movements can post amounts, and the choice is hard to change later.
4. When is a purchase recognised: at goods receipt (GR/IR clearing) or at invoice only?
5. Is a receipt that is reversed after its period closed posted into the current period or refused?
6. What is the retention and audit-export requirement for journal data?
7. Who signs off the posting rules for each document type? A named accountant, recorded here, is the proposal.
8. Is intercompany trading in scope (it also unlocks cross-company stock transfers, see [0022](0022-stock-transfers.md))?

## Consequences if accepted

New crate `crates/domains/finance`, new migrations, a `finance` module in the module registry, and posting hooks in procurement
and inventory. Until then those domains only record quantities and document totals, which is already true.

## Review record

Reviewer: _none yet_. Date: _none yet_. Decision: _pending_.
