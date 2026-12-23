# E-mailing documents

Atlas e-mails a purchase order, quotation, sales order or invoice **from your organisation's own mail account**. Atlas is not a mail
service: it logs in to the SMTP server you give it and sends as that account. Whether a message lands in the inbox or in spam is decided
by that account's provider and the recipient's server. Atlas sets up no SPF, DKIM or DMARC and cannot promise deliverability; if you
send from your own domain, ask your mail provider how to configure those for it. See ADRs 0039 and 0041 for what is and is not built. The mail holds a text summary and, unless you untick **Attach PDF**, the document as a PDF.

## Set it up

Administration > E-mail: fill the fields, switch it on, **Save**, then **Send test e-mail** to your own address. The test shows the
server's real answer, including its error text. The server administrator needs the **worker** (`atlas-worker`) running: it does the sending.

| Provider | Server | Port and security | User name | Password |
|---|---|---|---|---|
| Gmail / Google Workspace | `smtp.gmail.com` | 587 STARTTLS (or 465 TLS) | the full address | an **app password** (needs 2-step verification; your normal password is refused) |
| Outlook / Microsoft 365 | `smtp.office365.com` | 587 STARTTLS | the full address | a normal or app password. Microsoft has been switching off basic SMTP sign-in for many tenants; if the test says authentication failed, the tenant administrator must enable "Authenticated SMTP" for the mailbox, or use another provider |
| Your own SMTP server | its host name | usually 587 STARTTLS or 465 TLS | as the server requires | as the server requires |

Use the account's own address as **From address** (providers often rewrite or refuse a different one). Providers also cap how many mails
an account may send per day; the per-person hourly limit in Atlas does not replace that.

## What to expect

- A sent mail is **queued**, then **sent** or **failed**. If the server is down Atlas retries after 30 seconds, 2, 8 and 32 minutes
  (5 tries), then marks it failed with the server's message. "Sent" means the SMTP server accepted it, not that it was read.
- **The PDF** is made when you press Send and kept with the e-mail, so it shows the document as it was then, even if the order is
  amended later. It has your letterhead and logo from Administration > Branding, the lines, totals, the legal text for that document
  type and the people who prepared and approved it (with their signature images when they have one). It is at most 5 MB and 2000 lines.
  The Sent e-mails list shows its file name and size. The PDF font covers Latin letters, accents and the rupee sign; other scripts print as "?".
- Every mail is in the document's **Sent e-mails** list and in Administration > Sent e-mails (who, to whom, when, status).
- **The password is stored encrypted** (AES-256-GCM, bound to the organisation) with the server secret `ATLAS_SECRETS_KEY` (64 hex characters, for example `openssl rand -hex 32`), the same secret as the AI provider key (ADR 0039 addendum, ADR 0040). Atlas never shows it again. Set the secret for **both the API and the worker** (the worker opens it to log in); the Compose files pass it through. **Without it the page refuses to store a password** and says so, and a stored password fails with a plain message and is retried with the usual backoff (so a worker started without the secret loses nothing once it is added); nothing is stored or used in plain text. If the secret is lost or changed, save the password again. Keep a copy with your other secrets.
- **A password saved by an earlier version is encrypted automatically** the first time mail is sent, a test e-mail is sent or the settings are saved, once the secret is set. Until then it keeps working as it was.
- Still use a dedicated app password or a limited account that can only send mail, never a personal password.

## For the server administrator

- Mail servers on a private network or the same machine are refused by default. For an internal relay set `ATLAS_EMAIL_ALLOW_PRIVATE=1`
  on the **API and the worker** (the API sends the test e-mail). Do not set it where administrators are not trusted.
- `ATLAS_OUTBOX_RETRY_SECS` (worker, default 30) is the first retry wait; each next one is 4 times longer, at most an hour.
- The worker must be able to reach the mail server on its port.
- The worker writes a heartbeat every 10 seconds. If mail is queued and none has been written for 90 seconds, the E-mail settings page and
  the Sent e-mails lists say "Waiting for the background worker": start it with `cargo run -p atlas-worker`, or check `docker compose`.
