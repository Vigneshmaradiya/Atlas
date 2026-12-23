# 0039: E-mailing documents

Status: accepted. Extended by [0041](0041-email-pdf-attachment.md) (PDF attachment, worker heartbeat). Built: migration 0065, crate `atlas-email`, worker step `email.send`, API `/email/*`, Administration > E-mail and Sent e-mails, the Email action on purchase orders, quotations, sales orders and customer invoices.

## Context

People want to send a purchase order or an invoice to the partner from the document page. Atlas has no mail sending of its own, and
sending must not be lost when the mail server is down, must not double-send on a double click, and must be traceable.

## Decision

- **The organisation's own SMTP account.** Administration > E-mail holds server, port, security (STARTTLS, TLS, or none for localhost only),
  user name, password, from name and address, reply-to and an hourly limit per person. Atlas sends as that account. It does not run a
  mail server and makes no claim about deliverability, SPF, DKIM or spam filtering: those belong to the account's provider.
- **Queue, outbox, worker.** Sending writes an `email_messages` row, an `email.send` outbox event (carrying only the message id) and an
  audit entry in one transaction. The worker sends with no transaction open and records every try in `email_attempts`. Both tables are
  append-only for the app role (no UPDATE, no DELETE); status is derived: `sent` if an attempt succeeded, `failed` if an attempt is
  final (refused for good by the server, or the 5th failure), otherwise `queued`. The error text of the latest failure is shown.
- **Retries wait.** `drain_after` (atlas-reliability) adds `outbox_events.available_at`: a failed event is offered again after 30 s,
  2 min, 8 min, 32 min (`ATLAS_OUTBOX_RETRY_SECS` is the base; 0 retries at once, used by tests). Other events keep `drain`'s behaviour.
- **One send, once.** The endpoint takes an `Idempotency-Key` (the dialog sends one per opening). The `Message-ID` is derived from the
  message id. At-least-once delivery remains: a crash after the server accepted the mail and before the attempt row commits can send
  it twice, with the same Message-ID.
- **Only addresses the person typed or confirmed.** The dialog suggests the partner's address in an editable To field; the server
  never adds a recipient. Addresses are bare, validated, 1 to 5 in To and up to 5 in Cc; any control character or space (CR, LF)
  is refused in code and again by database CHECKs. The test e-mail goes only to the address typed.
- **Permissions.** `email.manage` (administrators) for settings, the test mail and the organisation-wide log. `email.send` for sending
  and for one document's list, granted to every role that holds a read permission of the four document types (standard roles
  through `@read`, custom roles by the migration), and the caller must also hold that document's own read permission. This includes
  the `viewer` role, following "roles that can read the document". Remove it from a role to stop that.
- **Content: text summary, and a PDF (ADR 0041).** The mail is plain text: the person's message, then a summary built on the server from
  the database (document number, date, status, partner, lines, subtotal, tax and total). The client sends no document content. Since
  ADR 0041 the document is attached as a PDF (made when the mail is queued) unless "Attach PDF" is unticked; v1 had no attachment.
  There is no view link: it would need a public, token-protected document endpoint, and a link that needs an account is little help
  to a supplier.
- **Rate limit.** Per person per hour, counted from audit rows (`email.queued`, `email.test_sent`), under a lock on the settings row.
- **Outbound address check.** The SMTP host is resolved, must be a public address (same rule as webhooks, `is_public`) and the
  connection goes to that address, with the certificate checked against the host name. `ATLAS_EMAIL_ALLOW_PRIVATE=1` lets an
  operator use an internal relay or a server on the same machine; never set it where administrators are not trusted.
- **Password storage.** The password is write-only for the API (never returned, never in audit or logs, blank keeps it) but stored as
  typed in `email_settings.password`, like webhook secrets (ADR 0011): the worker needs it, and Atlas has no encryption-key
  management yet. Database access therefore reveals it. Prefer an app password limited to sending.
- **New dependency: `lettre` 0.11** (MIT), the SMTP client. Writing SMTP, STARTTLS, AUTH, MIME encoding and header folding by hand
  is where injection and interoperability bugs live. Features: `smtp-transport`, `builder`, `tokio1`, `tokio1-rustls-tls`; default features
  are off so no native-tls/OpenSSL. New transitive crates: email-encoding, email_address, fastrand, nom, quoted_printable (licence
  0BSD, so `0BSD` was added to `deny.toml`), async-trait, webpki-roots (MPL-2.0, already allowed). `cargo deny check` passes.

## Not done

Supplier statements (no printable layout exists; only the customer statement has one), a view link, bounce handling,
read receipts, per-document templates, a "send again" button for a failed mail, encryption of the stored password.
