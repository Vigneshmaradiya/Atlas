# 0041: Stock valuation (moving average) and the posting engine

Status: **accepted for the foundation slice by the product owner's instruction; no accountant has reviewed it; Atlas makes NO
compliance claim for any country's inventory valuation or accounting rules.** Jurisdiction-neutral. This closes the
ecosystem gaps EC2 (posting engine), EC3 (goods receipt posts GRNI and valuation), EC4 (delivery posts COGS) and the first part of EC10
in `docs/strategy/product-plan.md`. It builds on [0024](0024-finance-domain-review.md), [0031](0031-accounts-payable.md) (GRNI),
[0036](0036-manufacturing-domain-review.md) and [0038](0038-accounts-receivable.md).

## What it does

- **Valuation: moving average per product and warehouse.** `stock_balances.value` is the money value of the quantity on hand,
  maintained next to `quantity` in the same statement. Every `stock_movements` row also stores its signed `value` and a derived
  `unit_cost`; movements stay append-only. Values are rounded to 2 decimals (half away from zero) so the balance value always equals the
  sum of the movement values.
  - Receipt from a purchase order: value is received quantity times the order line price (converted to the base unit).
  - Opening stock (data import): its `unit_cost`. No cost means value 0.
  - Manufacturing completion: components are issued at average cost; the finished product is received at the total consumed value.
  - Transfers: the out leg is valued at the source average and the in leg receives exactly that value, so the company total does not move.
  - Issues (delivery, production consumption, count loss) and count gains are valued at the current average. An issue that empties the
    balance takes the whole remaining value, so no rounding residue stays behind.
  - Reversals (goods receipt, delivery, production completion) use the cost of the original movements, not the current average,
    so the stock value returns to what it was.
- **Stock value report** (`GET /stock-valuation`, permission `valuation.read`): per company, warehouse and product quantity, value and average
  cost, a total, and a **reconciliation line** per company: the ledger balance of the inventory account named by the company's
  `goods_receipt` rule against the stock value, with the difference.
- **Posting engine** (`posting_rules`, permissions `posting_rule.read` / `posting_rule.write`): per company and event kind, one debit and one
  credit account plus the ledger currency. Event kinds: `goods_receipt`, `goods_issue_sale`, `goods_issue_production`,
  `production_receipt`, `stock_adjustment`. Defaults are offered from the starter chart (1300 Inventory, 5100 Cost of goods, the GRNI account
  from the finance account settings); the user confirms and saves them.
- **Posting is opt-in per company and per event kind.** With no rule, a stock movement posts exactly as before and creates no journal.
- **Journals** (same transaction as the stock movement):
  - goods receipt: debit inventory, credit GRNI at the received value;
  - delivery: debit cost of goods, credit inventory at the average cost issued;
  - production completion: debit finished-goods inventory, credit component inventory at the consumed value, using the
    `production_receipt` rule. **Work in progress is not modelled**: there is no WIP account, labour or overhead absorption, and
    no variance. `goods_issue_production` is accepted by the table and the API but **reserved: no flow uses it yet** (a future WIP slice);
  - stock count variance: gain debits inventory and credits the adjustment account (`stock_adjustment` rule); a loss swaps the sides;
  - reversing a goods receipt, delivery or completion posts a linked reversing entry (the original's lines with debit and credit swapped).
  Each generated entry is linked to its source document in `stock_journal_links` (append-only), which feeds _Related documents_.
- **GRNI and the AP match, no double posting.** Receipts credit GRNI at the order price. The existing supplier-invoice posting
  (0031) already debits GRNI for the received and not yet invoiced part at the invoice price and the rest to expense. Together they clear
  GRNI for a matched invoice. Nothing in `ap.rs` changed. To keep the two on one account, saving a `goods_receipt` rule is refused
  (409) if its credit account differs from the GRNI account in the finance account settings once that is set.

## Decisions

1. **System-generated entries and segregation of duties.** The journal table forbids posting an entry you created
   (`posted_by <> created_by`). A stock movement has one actor and nobody to hand a draft to, so a journal entry may carry an explicit
   `system_generated` flag, set only by the posting engine, and for such an entry the creator may post. The CHECK becomes
   `posted_by IS NULL OR posted_by <> created_by OR system_generated`, `journal::post` honours the flag, and the app role cannot update
   the flag (column-level grants). The entry is created and posted in the same transaction, never exists as a draft, and is audited
   (`journal_entry.created`, `journal_entry.posted`, `stock_posting.posted`) in the name of the user who moved the stock. A person
   cannot reverse such an entry by hand (409 "reverse the source document"); the reversing entry comes from reversing the receipt, delivery
   or completion.
2. **Where the code lives.** Finance owns the engine (`atlas_finance::stock_posting`): it reads `stock_movements` for amounts
   and writes journals. Inventory, procurement, sales and manufacturing never import finance; the API layer calls the engine after the
   domain call, in the same transaction, like AR does for sales facts (0020).
3. **One ledger currency per company.** Stock costs are taken as being in the ledger currency stored on the company's posting rules.
   Purchase order prices in another currency are not converted.
4. **Rules are validated when saved**: accounts belong to the company, are active and postable, and do not require a cost centre
   (a generated entry carries none).
5. **Fiscal period.** With rules configured, a stock movement needs an open fiscal period covering today, as every posted journal does;
   otherwise the movement is refused (409) and nothing is saved.
6. **Append-only.** Movements, links and journals are never edited; the rules table is configuration and is audited on every change.

## Known limits (needs a named reviewer)

- Moving average only. **FIFO, standard cost and per-product valuation methods are follow-ups**, as is period-end revaluation.
- Stock that existed before migration 0045 has value 0 and so dilutes the average at the next costed receipt. Opening stock imports add value
  but no journal, so they show as a reconciliation difference until an opening journal is entered by hand.
- No price variance account: an invoice price inside the match tolerance leaves a small GRNI residual. No landed cost, freight or duties.
- No WIP, no scrap, no labour or overhead (above). Transfers between companies are not supported by the stock module and do not post.
- A company with only some event kinds configured will not reconcile; the reconciliation line shows the gap.
- Reversing a goods receipt whose supplier invoice is already posted leaves GRNI to be corrected by the accountant.
- No revaluation journal when the stock value and the inventory account differ.

## Follow-ups

FIFO and per-product valuation method; WIP and production variance (`goods_issue_production`); price variance account and landed cost;
product-group account determination (rules by product group); period-end revaluation; multi-currency.

## Review record

Reviewer: _none yet_. Date: _none yet_. Decision: built for the product owner without accounting review.
