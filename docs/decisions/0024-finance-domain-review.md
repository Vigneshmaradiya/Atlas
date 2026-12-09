# 0024: Finance (FI) domain review

Status: **accepted for the foundation slice by the product owner's instruction (2026-12-09); no accounting professional has reviewed it;
Atlas makes NO compliance claim for any country's accounting or tax rules.** The accounting-review gate in
[0020](0020-sap-style-module-map.md) was waived for the foundation slice only. Everything outside that slice (valuation, automatic
postings from procurement and inventory, accounts payable, multi-currency revaluation, tax) still needs a named reviewer.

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

## Answers for the foundation slice (jurisdiction-neutral defaults)

These are defaults chosen to keep the slice neutral, not accounting advice. They are not reviewed.

1. **Countries and tax:** none. Tax, e-invoicing, statutory invoice numbering and mandatory reports are out of scope. Numbering is a
   simple per-company sequence (`JE-000001`).
2. **Chart of accounts:** shipped as a small generic template (about a dozen accounts) that a company can apply once and then
   edit. It is not a statutory chart, and Atlas does not maintain it against regulation changes. Account type and code are fixed
   after creation; name and active flag can change.
3. **Stock valuation:** not in this slice. Inventory still holds quantities only. Follow-up, needs a named reviewer.
4. **Purchase recognition (GR/IR or invoice only):** not in this slice. No automatic postings from procurement or inventory.
   Follow-up, needs a named reviewer.
5. **Reversal after the period closed:** the reversal is a new entry dated by the caller (default today) and posts into the period
   that covers that date, normally the current open one. It links to the original (`reverses_id`). A closed period is never
   written to. A date with no period, or in a closed one, is refused.
6. **Retention and audit export:** journal data is append-only and never deleted by the application; every state change is in the
   audit log. No export or retention policy is defined yet.
7. **Sign-off of posting rules:** there are no automatic posting rules in this slice, so none to sign off. Manual entries are
   posted by a person other than the creator (segregation of duties).
8. **Intercompany:** out of scope.

Foundation slice, as built: chart of accounts per company, fiscal periods (open or closed, close and reopen audited, reopen needs
its own permission), draft and posted journal entries with the balance enforced by a deferred database trigger, immutable posted
entries corrected only by a linked reversal, one currency per entry, and a trial balance read. Known limits: no opening balances
in the trial balance, no overlap constraint between periods beyond a check in code, drafts cannot be edited or discarded.

## Consequences if accepted

New crate `crates/domains/finance`, new migrations and a `finance` module in the module registry. Posting hooks in procurement and
inventory stay future work: until a reviewer signs them off those domains only record quantities and document totals.

## Review record

Reviewer: _none yet_. Date: _none yet_. Decision: the product owner accepted the foundation slice on 2026-12-09 without an accounting
review. Review of the follow-ups listed above is still _pending_.
