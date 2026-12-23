# 0039: E-mailing documents

Status: accepted. Extended by [0041](0041-email-pdf-attachment.md) (PDF attachment, worker heartbeat) and by the addendum below (sealed password, send again, supplier statement, font warning). Built: migration 0065, crate `atlas-email`, worker step `email.send`, API `/email/*`, Administration > E-mail and Sent e-mails, the Email action on purchase orders, quotations, sales orders and customer invoices.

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

A view link, bounce handling, read receipts, per-document templates. (Supplier statements, "send again" and encryption of the
stored password were built later: see the addendum.)

## Addendum: hardening (migration 0071)

- **The SMTP password is sealed.** It is stored with the AI provider key's vault ([0040](0040-ai-providers-and-key.md)): AES-256-GCM, server
  secret `ATLAS_SECRETS_KEY`, the organisation id as associated data. `atlas-email` uses `atlas_ai::Vault` instead of a second copy or a
  new shared crate. **Why not move it:** there is no dependency cycle (`atlas-ai` does not depend on `atlas-email`), so moving would only add a
  crate and churn the AI callers. The cost is that `atlas-email` (and so the worker) links `atlas-ai`; if a third user of the vault
  appears, move `secret.rs` to its own `atlas-secrets` crate then. No new third-party crate: `ring` was already built.
- **Existing passwords are never lost.** A migration cannot encrypt, so 0071 adds `password_sealed boolean DEFAULT false` and widens the length
  check (a sealed value is longer); existing rows stay as typed and `false`. They are sealed **lazily, in a transaction that commits**: when the worker
  delivers a mail, when a test e-mail is sent, or when the settings are saved, if the server has the secret (compare-and-set update, an audit entry
  `email.password_sealed` with no secret in it). The flag, not a `v1:` prefix, says what is stored, so an old password that starts with `v1:`
  is not mistaken for a sealed one. Without the secret an old password keeps working unchanged and stays unsealed.
- **No key, no plaintext.** Saving a new password without the secret is refused with a plain message (never stored as typed). A sealed
  password that cannot be opened (no secret, or a different one) fails the send with a plain "cannot be read" error that is retried with the
  normal backoff (a worker deployed without the secret loses nothing; after the last try the mail is failed and Send again recovers it) and the test
  e-mail says the same; there is no panic and no fallback. Sealing an old password is best effort (in a savepoint): if it fails, mail still goes out with the old password and sealing is retried. The settings response has `secrets_key_configured` so the page can say it. The
  worker needs the same `ATLAS_SECRETS_KEY` as the API (the production Compose file and `scripts/e2e-isolated.sh` now pass it to it).
  The API still never returns the password.
- **Send again.** `POST /email/messages/resend {message_id}` (with an `Idempotency-Key`, the scope is that path) queues a copy of a `sent` or
  `failed` mail: same recipients, subject, text and the **stored PDF bytes** (not re-made: it is the document as it was sent, it works for a
  statement whose period is not stored, and it cannot fail on a document that changed). It needs `email.send` plus the read permission of
  the original's document type, counts toward the hourly limit and is audited as `email.queued` with `resent_from`. A mail still waiting is refused (409).
- **Supplier statement** is a fifth document type (`supplier_statement`, `doc_id` = supplier, plus `company_id`, `currency`, `from`, `to`), read permission
  `finance.read` like `GET /suppliers/{id}/statement`. The API computes the statement with `atlas_finance::payments::statement` (so a supplier of
  another organisation is a 404) and hands plain text to `atlas-email`, which reads no finance tables. `email_messages.supplier_id` (composite FK)
  holds it. The PDF has its own column headings (date, document, amount, balance), no signature block. There is no supplier statement screen in
  the web app yet, so there is no button for it; it is API only for now.
- **Font warning.** The PDF layout already replaced characters the bundled Roboto cannot draw (Devanagari, CJK, ...) with "?". The
  dialog now says so first: `GET /email/context` returns `unsupported_characters`, read from the same laid-out sheet the PDF is made from
  (letterhead, signers and every line included). It shows only while Attach PDF is ticked. Bundling more fonts is not done.
