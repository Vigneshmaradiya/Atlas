# E-mail and signatures

**Who:** an administrator sets up e-mail once; anyone who can read a document can e-mail or print it.

## Set up e-mail (administrator)

Atlas sends through **your own SMTP account**; it runs no mail server. **Administration > E-mail**: server, port, security, user name,
password, from name and address, reply-to, and e-mails per person per hour. Choose **Save**, then **Send test e-mail** to an address you
type: the page shows the real answer of the mail server. Details: [E-mail operations](../operations/email.md).
Atlas makes no claim about delivery, SPF, DKIM or spam filtering; that belongs to your mail provider.

## E-mail a document

On a purchase order, quotation, sales order or customer invoice choose **Email**. The **Email this document** dialog has **To** (suggested from the
partner, editable), **Cc**, **Subject** and **Message**; choose **Send e-mail**. The e-mail holds your message and a plain-text
summary of the document. Sending is queued: the background worker sends it and retries if the server is down.
Status (queued, sent, failed with the reason) is shown on the document under *Sent e-mails* and in
**Administration > Sent e-mails**.

## Print and save as PDF

**Print** on a document opens the print layout; choose *Save as PDF* in the browser's print dialog to get a file. Logo, legal
name, address, footer and terms come from **Administration > Branding**.

## Signatures on printed documents

Printed documents end with signature lines for the people the record names: for example *Prepared by* and *Authorised by* on
purchase orders, requisitions, journal entries and customer invoices, with role, date and the person's saved signature picture
if they have one, otherwise their name only.

To save yours: open the account menu (your initials, top right), choose **Profile**, and find the *Signature* card. Draw on the pad and
**Save drawn signature** (**Clear** starts again), or use *Or upload an image*: a PNG or JPEG of at most 200 KB; **Remove signature** deletes it. Only you can set or remove your own.

This is a picture, **not a qualified electronic signature** and not legal proof of who signed.

## Common mistakes

- **Test e-mail fails.** Read the server's answer on the page; check port, security and password.
- **E-mail stays queued.** The background worker must be running.
- **Wrong recipient.** Atlas only sends to the addresses typed in the dialog; check To and Cc before sending.
- **Signature missing.** The person has not saved one, or did not prepare or approve that document.
