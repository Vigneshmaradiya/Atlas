# 0020: Tax engine (codes, groups, line tax, tax accounts, summary report)

Status: **accepted for the foundation slice by the product owner's instruction; no tax adviser or accountant has reviewed it; Atlas
makes NO compliance claim for any country's tax rules; rates and rules are data the organisation owns.** This ADR is
jurisdiction-neutral. Presets are illustrative sample data, not legal advice.

## What it does

- **Tax codes** per tenant (`tax_codes`): code, name, rate in percent (`NUMERIC(7,4)`), kind `output` (sales) or `input` (purchases),
  an inclusive/exclusive pricing flag, effective-from/to dates and an active flag. A code is resolved at the document's date:
  inactive, outside its dates, or of the wrong kind for the side (output for sales, input for purchases) is refused (422).
- **Tax accounts** are mapped per code and company (`tax_code_accounts`, composite FKs): output codes post to a liability account,
  input codes to an asset account. Posting a document that uses a coded tax with no mapped account is refused (409).
- **Tax groups** (`tax_groups`, `tax_group_members`): several codes of one kind on one line, additive or compounding (each member's
  base includes the tax of the members before it). Groups are immutable apart from name and active; to change one, make a new one.
- **Line tax**: quotation, sales order, purchase order and both invoice kinds carry `tax_code_id` or `tax_group_id` (at most one).
  Tax is computed in Rust (`atlas_tax::compute`), never in the browser. A line with no selection takes the product's default
  (`default_output_tax_code_id` / `default_input_tax_code_id`); a line with neither keeps the old behaviour (below).
- **Exemptions**: a customer or supplier can be flagged exempt with a reason; their documents compute zero tax.
- **Rounding** is a tenant setting (`tax_settings.rounding_mode`): `line` (default) rounds every line's tax half-up to 2 places;
  `document` rounds each code's total once, half-up, and puts the residual on the last line carrying that code.
- **Inclusive pricing**: the entered price contains the tax; tax is `gross - gross / (1 + rate)` (compounding groups divide by the
  product of the factors) and the line total stays as entered. Supported on sales documents and customer invoices. Refused (422)
  on purchase orders and supplier invoices in this slice: goods-receipt valuation and the GRNI split use the order price, and a
  gross price would inflate inventory.
- **Posting**: a customer invoice credits revenue for the net, and tax payable per code; a supplier invoice debits the input tax
  account per code and the rest as before. This fixes the caveat in [0017](0017-accounts-receivable.md) ("tax not booked
  separately") for coded tax. Void and cancel reverse the whole journal, so the reversal mirrors every tax line.
- **Snapshots**: each invoice line stores the code and rate it used in `customer_invoice_line_taxes` /
  `supplier_invoice_line_taxes` (insert-only, draft-only), so later edits of a code never change a posted document.
- **Old data stays valid**: the existing per-line `tax_rate` columns are the _ad-hoc_ code. A line with a rate and no code computes
  exactly as before (`round(round(q*p,2)*rate/100,2)`), is stored as a component row with no `tax_code_id` (reported as "Ad-hoc"),
  and is **still booked inside revenue / expense** because an ad-hoc rate has no account. Migration 0051 backfills component rows
  for existing invoices so the report reconciles to their `tax_total`.
- **Tax summary report** (`tax_report.read`): per code for a date range and company, output tax, input tax and net payable, with
  base amounts, and a drill to the documents. A document counts in the period of its posting entry; a voided or cancelled one is
  also counted negatively in the period of its reversing entry, so each code's total equals the movement on its mapped account.
- **Presets** (`POST /tax/presets/load`): "Standard 20%", "Reduced 5%", "Zero 0%" and "Exempt" are loaded as ordinary codes (one
  output and one input each), flagged `illustrative`. The setup wizard can offer them. Nothing is loaded unless asked.

## Not in this slice

Withholding or reverse-charge, e-invoicing, filing returns, tax on stock postings (goods receipt, delivery COGS), tax on journal
entries, per-line-item exemption certificates, multi-currency tax rounding differences, inclusive pricing on purchasing, quotation
and order header totals with tax (the lines show it). Credit notes do not exist yet; correction is by reversal.

## Permissions

`tax_code.read` (everyone through `@read`), `tax_code.write` (accountant, admin), `tax_report.read` (through `@read`).
