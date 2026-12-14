# Design concepts for the paused features

Status: **proposal, no code**. Written against the current Atlas design system (ADR 0058: soft ground, glass panels, pill controls,
black active pill, Manrope, one `--panel-pad` gutter, `PageHeader` + `FilterBar` + `Panel` + `DataGrid`). Each concept uses only
components that already exist, plus the few new ones named at the end. The rules applied to every screen come from the taste
checklist, read for an app: one button pair, one card style, one radius scale, 44px targets, a visible focus ring, every state
designed (empty, loading, error, done), text contrast AA, nothing moves unless it explains a change.

Principles shared by all of these:

1. **Evidence is shown where the decision is made.** A document page shows its proofs (files, PDF, delivery, mails) in a right-hand
   rail, never on a separate "documents" page you have to remember to open.
2. **Say what is true, not what is hoped.** A badge reads "Archived copy, sealed 14 Dec 09:12", not "Compliant". No page claims a
   certification (see `docs/strategy/compliance-roadmap.md`).
3. **Every irreversible step has a preview first** (revaluation, country pack switch, backup restore): a dry run with the numbers,
   then a black pill to confirm.
4. **One timeline per document.** Comments, mails, approvals, files, postings and proofs are one chronological list with the same
   row design.

## 1. Evidence and documents

### 1.1 Attachments (document rail)

Every record page (PO, invoice, delivery, supplier, journal) gets a **right rail panel** of 320px (collapses under the content below
1280px): `Files 3`. Layout, top to bottom:

- A drop zone that is also the empty state: dashed, 28px radius, a circular paperclip icon, "Drop files or paste a screenshot",
  a white pill "Choose files". Types and limit written in one muted line ("PDF, images, spreadsheets up to 25 MB").
- File rows (56px, same grid as tables): a 40px rounded thumbnail (first page for PDFs), name (middle-truncated, tooltip), a chip row
  (`Invoice`, `Delivery note`, `Contract`: the user picks a kind, three suggestions shown), who and when, a round "..." menu
  (Preview, Download, Replace, Remove).
- Upload shows an inline progress pill in the row, then a green check; a virus-scan state appears as a small amber pill "Checking"
  that becomes "Clean". Failed files stay in the list with a red pill and a "Try again" ghost button, never silently vanish.
- Preview opens a full-height sheet (not a modal): the file left, the metadata and the audit of who saw it right. Arrow keys move
  between files; `Esc` closes.
- Posted documents: the rail says "Sealed" with a lock; files can be added (a late proof) but not removed, and the list shows
  "Added after posting" on those rows.

### 1.2 Archived PDF at issue

When a document is issued, Atlas stores the exact PDF it produced. On the page header, next to the status pill, a quiet pill
"Copy archived" (hover: hash prefix, time, template version). The Print button becomes a split pill: **Print** (live render) and a
menu with **Open archived copy** and **Compare with current**. "Compare" shows two panes and highlights fields that changed since
issue (for example a supplier address), because the archived copy is what the other party received.

### 1.3 Proof of delivery

A delivery record gets a **Proof** step in its stepper (Prepared, Dispatched, Delivered, **Proven**). The Proof panel:

- Three tiles in a row: **Signature** (a canvas with a round "clear" button, typed name and role below), **Photos** (camera or file,
  up to 6, 3-column thumbnails), **Note** (one text line, "Left with reception").
- A status line with time and place ("Received by A. Mehta, 12 Dec 14:05"). If the courier uses a link, the same panel is the
  public page: one card, large type, one black pill "Confirm delivery", works on a phone at 390px.
- On the order, a green pill "Proof on file" links to it; missing proof after delivery shows an amber "No proof yet" in lists so
  nothing is chased from memory.

### 1.4 Real e-mail sending

"Send" on a document opens a **right sheet**, not a dialog: To (chips, validated, contacts suggested), Subject, a body preview in a
paper-white card (what the recipient sees, with the PDF attached as a file chip), and a footer with Cancel (white pill) and
**Send** (black pill). After sending, the timeline row shows Sent / Delivered / Opened / Bounced as small pills; a bounce turns the
row red with the reason and a "Fix address" action. Settings page "E-mail": sender name, reply-to, a **Send test** button, and a
plain status card ("Connected, last sent 2 min ago" or the exact error). Until configured, Send is disabled with an inline reason and
a link to the settings, never a silent failure.

### 1.5 Evidence pack

On a document: **Evidence pack** (white pill). A sheet lists what will be included as checkboxes with counts (PDF copy, files,
approvals trail, postings, mails, delivery proof, ledger position and hash), one line of "what this proves and does not prove", and a
black **Download ZIP** pill. The result is one file plus a manifest with hashes. This is also the answer to "what do I give the
auditor".

## 2. Money and compliance

### 2.1 Exchange differences and revaluation

- **Settlement shows the difference live.** On a payment against a foreign-currency invoice, a small card under the amounts:
  "Invoice booked at 83.10, paid at 84.02: exchange loss 92.00 INR", with the posting account chosen from finance settings. The
  number is large, the formula is one muted line.
- **Month-end revaluation** (Finance > Periods > Revalue): a 3-step panel. 1 Pick period and rate source, 2 **Preview** (a table of
  open foreign balances: account, currency, balance, rate used, new value, difference, with a total pill coloured by gain or loss),
  3 **Post** (black pill, then a link to the posted entry and its automatic reversal on day 1 of the next period). Nothing is posted
  from the preview; a re-run before posting just replaces the preview.
- Reports gain a currency switch (document, company base) in the filter bar with the same labelled-field rules.

### 2.2 E-invoicing

A document stepper adds **Compose, Validate, Submit, Accepted**. The Validate step is the interesting one: a checklist card with
each rule as a row (green check, amber warning, red cross), each failing row linking to the field on the form that fixes it
("Buyer tax ID missing" scrolls and focuses the field). Format chosen by the country pack, shown as a chip (UBL 2.1 / Peppol
BIS 3.0). A raw XML tab for the technical user, read-only, with copy. After submit, status pills come from the network's
responses; rejected shows the reason and a **Correct and resubmit** action that creates a credit note when the law requires it.

### 2.3 Country packs

Administration > **Country packs**: a grid of rounded cards, one per region (name, flag-free: a two-letter monogram, what is inside:
tax codes, chart template, document layouts, e-document format). Card states: Available, Installed, Update. Install opens a
preview sheet "What will be added" (counts and examples, "nothing existing is changed or deleted"), then a black pill. Every
pack page ends with a plain "What this pack does not do" list. Per-company assignment sits on the company page with a labelled
select, so a group with two countries is two selects, not one global switch.

### 2.4 Segregation of duties

Administration > **Duty separation**: a matrix. Rows are duties (Create supplier, Approve payment, Post journal, Receive goods,
Release payment), columns are roles; a cell is a round dot (can) and conflicts are drawn as a thin connector between two dots in the
same role with an amber pill "Conflict: create supplier + approve payment". Above it, one sentence of the current policy and a
switch "Block conflicts when assigning roles" (off by default, with a preview of how many people it would affect). On the user
page, assigning a role that creates a conflict shows the conflict inline before saving and requires a written reason if allowed.
A **Violations report** lists people holding conflicting rights and actual cases where one person did both steps on one document.

## 3. Operations and housekeeping

### 3.1 Scheduled backups

Administration > **Backups**: top row of three KPI tiles (Last backup: time and size; Next: time; Last restore test: time and
result). Under it a schedule card (frequency select, time, retention in days, destination: local folder or S3-compatible bucket)
and a history table (time, size, duration, checksum, verified pill, row menu: Download, Verify, Restore). **Restore** is a guarded
flow: it only restores into a new database by default, shows the dry-run diff (schema version, row counts), requires typing the
organisation name, and says plainly that restoring over live data replaces it. A red banner appears on every admin page if the
last backup failed or is older than 2x the schedule.

### 3.2 Dependency vulnerability check

Administration > **Security**: a summary row (Critical 0, High 1, Medium 4 as pills, last scan time, a white **Scan now** pill),
then a table (package, installed, fixed in, severity pill, advisory link, status: Open / Accepted with reason / Fixed). The page
states its scope in one line ("checks known advisories for the packages in this release; not a penetration test"). The same
result is exposed as a CLI exit code and a CI step so it blocks a release, and the Home dashboard shows a single quiet tile only
when something is High or Critical.

### 3.3 Written user guides

Help is already searchable (`/help`). The concept makes it **task-first**: four large cards (Set up your organisation, Buy and pay,
Sell and collect, Close the month), each opening a guide with a left step list that tracks scroll, worked examples in a tinted
panel using the demo data, and a floating "Do this now" pill that deep-links to the real screen with the example prefilled (like
the existing "Use this example"). A role switch (Administrator, Buyer, Accountant, Warehouse, Sales) filters what is shown. Every
guide ends with a "Check yourself" list of three observable results ("a draft journal appears in Journal entries"). Guides live as
Markdown in the repo, are the single source for `/help` and `docs/`, and a test fails if a guide names a page or button that no
longer exists.

## New shared components needed

`FileRow` and `DropZone` (attachments), `SplitPill` (Print and archive), `Stepper` (delivery, e-document), `ChecklistCard` (validation
rules), `ImpactPreview` (revaluation, pack install, restore: table plus total pill plus black confirm), `MatrixGrid` (duty
separation), `SignaturePad` (proof of delivery), `StatusBanner` (backup failure). All use the existing tokens and the grid gutter.

## Build order (design and data first, then screens)

1. Attachments rail + archived PDF + e-mail sheet (everything else hangs on stored files and sent mail).
2. Proof of delivery + evidence pack.
3. Exchange differences + revaluation preview.
4. Segregation of duties matrix (small, high audit value).
5. Backups and the vulnerability check (operations).
6. E-invoicing and country packs (largest; needs the first country decision and a legal review).
7. Task-first guides, written as each feature lands.
