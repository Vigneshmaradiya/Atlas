# 0044: Print layouts and branding per organisation

Status: accepted. Implements product-plan items E4 (print templates) and B7 (white-label), in their smallest useful form.

## Decision

- **Print is the browser's print.** No PDF library and no server-side rendering. A `Print` button calls `window.print()`;
  "Save as PDF" is the destination the browser's own print dialog offers. The document title is set to the document's
  name while the dialog is open, so the suggested file name is meaningful.
- **One shared sheet.** `PrintSheet` (`apps/web/src/components/print.tsx`) lays out any document: letterhead (logo, legal name,
  address, tax number), title, number and date, parties, facts, lines table, totals, notes, the legal text for that document
  type, signature lines and a footer. Each detail page passes its own data; there is no per-document template language.
  Documents covered: purchase order, quotation, sales order, delivery note, customer invoice, supplier invoice, journal entry,
  production order, customer statement.
- **The sheet exists only while printing.** It is mounted (through a portal beside the app) when the print media query matches or
  `beforeprint` fires, and removed afterwards, so it never duplicates text on screen. The stylesheet (`src/print.css`) hides every
  other child of `body` in print, sets A4 with margins, repeats the table header on each page, avoids splitting rows, and numbers
  pages with CSS counters in the `@page` margin box. Browsers without margin boxes (Firefox) print without page numbers.
- **Branding is per organisation** (`branding`, `branding_logos`, `branding_doc_texts`, migration 0048; RLS on `tenant_id`, audit
  entry in the same transaction for every change). Fields: legal name, address lines (up to 6), tax or registration number,
  footer text, accent colour (`#rrggbb`), "show logo in the top bar", and legal text per document type (up to 2000 characters).
- **Logo.** Raw image bytes in `branding_logos`, at most 512 KB, one per organisation. The type is decided by sniffing the bytes
  (PNG, JPEG, WebP, SVG); the client's `Content-Type` is ignored. **SVG is rejected, not sanitised**: scripts, `foreignObject`,
  embedded objects, entities, `data:` and `javascript:` URLs, event-handler attributes, `@import` and any `href` leaving the file
  fail validation. Rejecting is simpler to get right than rewriting markup. The logo is served with `nosniff` and a sandboxing CSP,
  and the web app shows it through an `<img>` (which never runs SVG script).
- **API.** `GET /branding` and `GET /branding/logo` for any signed-in user (every printed document needs them); `PUT /branding`,
  `PUT /branding/logo` (raw body) and `DELETE /branding/logo` need `branding.write`. Permissions `branding.read` and `branding.write`
  are added; `branding.read` reaches the standard roles through `@read`, `branding.write` only through the administrator's `*`.
  The standard-roles seed function is redefined with every earlier grant kept.

## Consequences

- No new dependency. Print quality depends on the browser; layouts were not checked on paper in every browser.
- A logo is fetched with the bearer token and shown from a blob URL, so it needs one extra request per session.
- Languages and per-customer templates (the rest of E4) are not done: text on the sheet is English, and the legal text is one
  block per document type.
- Not covered: emailing a document, numbering or tax-invoice formats required by a country (GST invoice fields beyond the free
  tax-number line), and a company-level (rather than organisation-level) letterhead. Add them when a customer needs them.
