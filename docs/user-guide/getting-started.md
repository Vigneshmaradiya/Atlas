# Getting started

**Who:** the person who installs Atlas, then the first administrator.

## 1. Install

Atlas runs from one Docker Compose file. The short version, from a checkout of the repository:

```sh
./scripts/install.sh --admin "Your Org" you@example.com
```

It writes random secrets, starts Postgres, the API, the background worker and the web app, creates your organisation and prints a
one-time sign-in link (valid 30 minutes). The full guide, with prerequisites, a public host with HTTPS, and backup, is
[Install Atlas](../operations/install.md).

## 2. First sign-in

1. Open the link the script printed and choose a password.
2. Next time, go to your organisation's address and choose **Sign in**.
3. You land on **Home**. Your name and a menu appear; the menu shows only what your role may use.

The first administrator holds the `admin` role. Atlas sends no e-mail by itself until you set up
[Administration > E-mail](email-and-signatures.md); people are given a temporary password or a link by hand.

## 3. Run the setup wizard

Open **Administration > Setup**. On a new organisation it asks for:

- the organisation name, the country, the currency, and the month your fiscal year starts;
- a **starter pack**: Trading, Manufacturing, Services or Retail.

Choose **Set up my organisation**. It creates your first company, a starter chart of accounts, twelve monthly fiscal periods,
units of measure, a warehouse (for the packs that hold stock) and switches on the modules of that pack. All of it can be
changed afterwards.

## 4. Work down the checklist

The same page then shows the **Setup checklist**. It is worked out from your real data, so it is always current:

1. Create your company
2. Set up the chart of accounts
3. Open a fiscal period
4. Invite your team
5. Add your products
6. Enter opening stock
7. Post your first document

Each open item has an **Open** button that goes to the page where you finish it.

![The Setup checklist with every item done](img/setup-checklist.jpg)

## 5. Add a second person

Atlas will not let the person who created a document approve or post it. Add at least two people
(**Administration > Users > Add user**, tick a role, copy the temporary password, pass it on safely), or invite them by e-mail
link under **Administration > Invitations**. See [Administration and security](administration.md).

## 6. Try the first cycle

Follow [Procure to pay](procure-to-pay.md): supplier, product, purchase order, approval, receipt, supplier invoice, payment.
The in-app **Help** page (account menu > Help) has the same first-day path as a clickable list.

## Common mistakes

- **Running as one person only.** Approving and posting are refused for the author. Use two accounts.
- **Posting before the finance settings are chosen.** Choose accounts once under **Finance > Finance settings**
  ([Finance](finance.md)).
- **Changing `ATLAS_PUBLIC_URL` after people exist.** It is the token issuer; people would be signed out. See the install guide.
