# 0041: A PDF of the document attached to the e-mail

Status: accepted. Builds on ADR 0039. Built: migration 0067 (`email_attachments`, `worker_heartbeat`), `atlas-email` `pdf` module,
the "Attach PDF" box in the Email dialog, `GET /email/status`.

## Context

ADR 0039 sent a plain-text summary and no attachment. People expected the document itself, the way it prints, as a PDF.

## Decision

- **Pure Rust, no browser.** The print sheets are drawn by the browser's print engine; a server cannot reuse that without a headless
  browser, which is a heavy, fragile thing to ship and run. The PDF is laid out and written in Rust instead, to look like the print
  sheet (letterhead, document, party, lines, totals, terms, signed-by), not to match it pixel for pixel.
- **Library: `krilla` 0.8 (MIT or Apache-2.0), one new direct dependency.** Evaluated: `pdf-writer` (the layer under krilla) means
  writing font embedding, a ToUnicode map and PNG decoding with alpha (signatures are usually transparent PNGs) by hand. `printpdf`'s
  default `html` feature pulls in a large layout stack and its licence is "MIT AND BSD-3-Clause". `genpdf` is EUPL and builds on an old
  printpdf. krilla subsets the font (a PDF is tens of KB, not the 360 KB font), embeds PNG and JPEG, and compresses. It has no text
  measuring API, and right-aligned amounts and wrapping need glyph widths, so `pdf.rs` reads the width table and character map of the
  one bundled font itself (about 40 lines) and draws glyph by glyph. That is why krilla's `simple-text` feature (rustybuzz) is off.
  Tables are drawn by hand: no pure-Rust option has a table widget that paginates with a repeated header; the layout code is about
  300 lines. `cargo deny check` passes (about 37 new transitive crates, all permissive).
- **Font: Roboto Regular, SIL OFL 1.1**, bundled in `crates/platform/email/assets` (noted in `THIRD_PARTY_NOTICES.md`). It has the rupee
  sign (U+20B9) and Latin accents, which the PDF built-in fonts (WinAnsi) do not. A character it lacks prints as "?". Devanagari, Tamil
  and other scripts are not supported in the PDF; the text summary in the mail body still carries them.
- **Made when the e-mail is queued, stored with it.** A sent e-mail must show the document as it was when it was sent, and the
  documents can change afterwards (an order is amended, an invoice gets paid). So the API renders the PDF in the same request and
  stores the bytes in `email_attachments` (insert-only for the app role, RLS by tenant, composite foreign key to the message, at most
  5 MB by CHECK, file name limited to letters, digits, dot, dash and underscore by CHECK). The worker only reads those bytes, so a
  retry sends the identical PDF, and a document that cannot be made into a PDF fails the Send with a clear 422 (over 5 MB, or more than
  2000 lines) instead of failing later in the worker. Regenerating at delivery time was rejected: it would send a different document than
  the one the person saw and approved.
- **Content follows the print sheet.** Organisation name, address, tax number, logo (PNG or JPEG only), accent colour, footer and the
  legal text for the document type come from Branding. The signed-by block comes from the document's real trail (the same functions
  the print sheet's API uses): purchase order Prepared by and Authorised by (approval steps); quotation and sales order Prepared by,
  Authorised by, plus a blank "Customer acceptance" line; invoice Prepared by and Authorised by (the person who posted it). A line
  nobody signed stays blank. A signature image appears only for a person in that trail who has one. The words "not a legally qualified
  electronic signature" appear only on the Account page, not on any print sheet, so they are not in the PDF either. Money is formatted
  from the database's decimal text (en-IN grouping), never through a float. A picture that will not decode is left out rather than
  blocking the mail.
- **Mail format.** `multipart/mixed`: the plain-text message and summary stay the first, readable part; the PDF follows as
  `application/pdf`, named `<Document type>-<number>.pdf` with every other character replaced by a dash. "Attach PDF" is a box in the
  dialog, on by default (`attach_pdf` in the API); unticked, the mail is exactly the ADR 0039 plain text.
- **Worker heartbeat.** The worker writes the single row of `worker_heartbeat` every 10 seconds (it is global, not tenant data: it
  tells one organisation about another only that a worker ran at that time). `GET /email/status` says `worker_waiting` when this
  organisation has mail that is neither sent nor finally failed and the heartbeat is older than 90 seconds or missing. The E-mail
  settings page, Sent e-mails and a document's Sent e-mails list then show "Waiting for the background worker". A very long batch of
  slow sends can delay the heartbeat past 90 seconds and show the warning once; it clears itself.

## Not done

Notes, ship-to and due-date facts of the print sheets, a PDF of other document types, PDF/A, text in scripts the font lacks, a view
link, regenerating or "send again" for a failed mail.
