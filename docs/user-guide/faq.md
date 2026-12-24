# FAQ and troubleshooting

## I cannot see a menu item

Your role may not hold its permission, or an administrator switched the module off (Administration > Modules). **Administration >
Roles** shows what a role can open.

## A button is greyed out or missing

Usually segregation of duties: you created the document, so someone else must approve or post it. Otherwise the status does not
allow it (a posted document cannot be edited; reverse it) or the period is closed.

## "No open fiscal period" when posting

**Finance > Periods**: open or create a period that covers the document's date. Closed periods take no entries; reopening needs its
own permission.

## Posting a supplier invoice is refused

Choose the account mapping under **Finance > Finance settings** for that company, and make sure the invoice matches the order and
receipt within the tolerance (or give a reason when posting despite the mismatch).

## A foreign-currency document is refused

Add the day's exchange rate under **Administration > Currencies**. Posting a foreign payment also needs the exchange gain and loss
accounts in Finance settings.

## I made a mistake in a posted document

Reverse it: a goods receipt (**Reverse** on the receipt), a delivery (**Reverse delivery**), a journal entry (**Reverse**), an invoice
(**Void invoice**), a production completion (**Reverse**). Both the original and the correction stay visible.

## No e-mail arrives

Check **Administration > Sent e-mails** for the status and reason, run **Send test e-mail**, and make sure the worker runs. A new
user's password or reset link is passed on by hand; Atlas does not mail it.

## Stock alerts or e-mail never leave the queue

The background worker (`atlas-worker`, the `worker` container) is not running. Start it.

## An import says nothing was imported

If any row fails, nothing is imported. Open **Problems found** after **Check file**, fix the rows and try again.

## Ask Atlas says free-form questions need a model

No AI model is configured. See [Ask Atlas](ask-atlas-and-glossary.md). Use the rule-based examples, or ask an administrator.

## An error says "Reference" with a code

That code identifies the request in the server's log. Copy it (the *Copy* button next to it) and give it to whoever runs Atlas: it
finds what went wrong without you describing it. Nothing from inside the server is shown on screen. Other messages in plain words:
*You don't have permission* names the permission your role lacks, which an administrator can add under **Administration > Roles**;
*Try again in N seconds* means you went over the allowance for a moment; *Atlas cannot be reached* (a banner) clears itself when the
connection returns, or with *Retry*. If your session ends while you work, Atlas asks you to sign in and then returns you to the same page.

## I forgot my password

Ask an administrator to copy a one-time reset link from **Administration > Users** (row actions). *Forgot password* on the sign-in page only prepares a link; Atlas sends no e-mail for it unless your operator has arranged that.

## Where do I report a bug or ask for a feature?

The project's repository on GitHub. Not every module is complete; see the
[roadmap](../strategy/roadmap.md) for what is planned.
