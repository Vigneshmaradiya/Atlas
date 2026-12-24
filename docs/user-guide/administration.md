# Administration and security

**Who:** administrators.

## People

- **Administration > Users > Add user**: name, e-mail, tick at least one role, **Create user**, then copy the **Temporary password**
  (shown once) and pass it on safely. Atlas sends no e-mail for this. **Deactivate** signs a person out and blocks sign-in; history stays.
  A row action copies a one-time **Reset link**. Requests to join (see Organisation) wait under *Pending requests* for **Approve** or **Decline**.
- **Administration > Invitations**: invite by e-mail link with a role.
- **Administration > Roles**: standard roles cannot be edited; duplicate one (**New role** or the row menu), untick what it should not do,
  save, then give it on the Users page. You can only include permissions you hold.

## Approvals

- **Purchasing > Approval policy**: steps by order size for purchase orders (and two approvers for large requisitions).
- **Administration > Workflows**: configurable approval steps per document type with conditions (amount, company, warehouse) and an
  approver (a role or one person, any or all holders). Start from an example, read the plain-words explanation, activate it,
  and try **Who would approve?**. Documents already waiting keep the version they started with. Enforced today for purchase orders,
  requisitions and supplier invoices; sales orders, customer invoices and journal entries can be defined but their actions do not
  check it yet. It is an approval-step editor, not a designer of document states.

## Organisation and companies

**Organisation** (name, address, custom domain, who may join by e-mail domain), **Companies** (legal entities and fiscal years),
**Currencies**, **Partners** (connected companies; invite from a supplier or customer record), **Branding**, **Custom fields**
(extra fields on suppliers, products and purchase orders), **Modules** (switch parts of Atlas on or off).

## Integration

**Administration > Webhooks > Add endpoint**: an https address and the events to send. Each call is signed; the secret is shown
**once**. Failed calls are retried; the delivery log has **Send again**. Your receiver should verify the signature and ignore an
event id it has already handled.

## AI usage and cost

**Administration > AI usage and cost** (`/ai/usage`, needs the AI settings permission) shows tokens per day, person and model, with filters,
and a cost **estimate** from the price you enter per model; the default price in the AI settings covers any model without its own. Calls with no price at all are counted but left out of the cost. It is not a bill.

## Security and audit

- Row-level security in the database keeps organisations apart. The server checks every action; the interface only hides.
- Every state change writes an audit entry in the same transaction.
- Secrets are stored sealed: the **SMTP password** (Administration > E-mail) and the AI provider key are encrypted with a server secret and never shown again. See [E-mail operations](../operations/email.md).
- **Administration > Ledger integrity** verifies the hash chain over posted entries and the audit log. It proves that rows were not
  altered; it is not a compliance claim.
- Your own account: account menu > **Profile** (name, language, signature, password, where you are signed in) and security settings.

## Backup and restore

Not an app screen. Use `./scripts/backup.sh` and `./scripts/restore.sh` and read
[Install Atlas](../operations/install.md#backup-and-restore-postgres), [upgrades](../operations/upgrades.md) and the
[runbook](../operations/runbook.md). Keep `deploy/.env` with every backup.

## Common mistakes

- **Giving everyone `admin`.** Duplicate a standard role and remove what is not needed.
- **Losing the webhook secret.** It cannot be shown again; replace it.
- **Changing the organisation address.** The old address stops at once; nothing redirects.
