# 0037: First-run setup, setup checklist and invitations

Status: accepted. Migration `0041_onboarding.sql`; crate `atlas-onboarding`; API `apps/api/src/onboarding.rs`.

## Why

[0029](0029-packaging.md) left the first organisation to a script and said a guided setup was future work. A new
administrator needs to reach a working organisation without knowing which screens come first, and needs to add colleagues
without relaying passwords out of band.

## Decisions

1. **Setup wizard (A1).** `POST /setup/apply` (`setup.run`) takes the organisation name, country, currency, fiscal year
   start month and an **industry pack** (trading, manufacturing, services, retail). In ONE tenant transaction it calls the
   existing domain functions: `create_company`, finance `apply_template` (chart), twelve monthly `create_period`s for the
   fiscal year containing today, `create_unit` per pack unit, `create_warehouse` (packs with stock), and `set_module` to
   bring the switchable modules to the pack's set (dependents off first, needed modules on first). Each of those audits
   itself; `setup.applied` is audited too. A failure rolls back all of it.
2. **Packs are versioned in code** (`crates/domains/onboarding/src/setup.rs`), not data: a pack is a short list of modules,
   units, a warehouse and recommended standard roles. `tenant_setup.pack_version` records which version was applied, so a
   later change to a pack does not rewrite history. `GET /setup/packs` lets the UI show them without a second copy.
3. **Idempotent.** A per-tenant advisory lock serialises callers. If a `tenant_setup` row exists the call changes nothing
   and returns it (`applied: false`), even if another pack is requested. An organisation that already has a company but no
   record (an older install) is refused with 409: it is not new, and the wizard must not guess at its data.
4. **What the pack does not do.** "Default numbering" needs no setup: document numbers (`PO-000001`) are already per company
   and created on first use. "Role templates" are the standard roles every organisation already has (seeded by
   `atlas_seed_standard_roles`); a pack only lists which of them to hand out first. `country`, `currency` and fiscal start
   month are stored on `tenant_setup` for later features; the existing ledgers still carry currency per document, and no
   code reads these defaults yet.
5. **Checklist (A4).** `GET /setup/status` (`setup.run`) computes every item from real data on each call (company, chart,
   period, users invited, products, opening stock, first document) and leaves out items of switched-off modules. Nothing
   is stored, so it cannot drift from reality. It is shown as a card on Home to holders of `setup.run` until complete, and as
   the Setup page, which also hosts the wizard when no company exists.
6. **Invitations (A3).** An administrator (`invitation.write`) invites an email with a role the inviter could grant
   themselves (the same no-escalation rule as creating a user). The token is 244 random bits; **only its SHA-256 is stored**
   (hashed in SQL, no new dependency). Expiry is 7 days. One open invitation per email and organisation (partial unique
   index). *Resend* replaces the token and the expiry (the old link dies at once) and also revives an expired invitation;
   *revoke* stops one that has not been accepted. Status (`pending`, `expired`, `accepted`, `revoked`) is derived from the
   timestamps. Every step is audited.
7. **Accepting is public and guarded by the token alone.** `GET /invitations/lookup` and `POST /invitations/accept` need no
   sign-in. The tenant is not known before the token is resolved, so the lookup runs on the owner pool, exactly like
   `find_user`, keyed on the unique token hash. Accepting creates the account in Keycloak through the existing provisioner
   with a temporary password (shown once, changed at first sign-in), then adds the user and role and marks the invitation
   accepted in one tenant transaction that re-checks the invitation is still open; if that fails the provider account is
   deleted, as in `POST /users`. The audit actor for `invitation.accepted` is the new user.
8. **First admin script.** `create-first-admin.sh` no longer creates a company or units, so a fresh install lands in the
   wizard. Existing installs are unaffected.

## Limits (honest)

- **No email is sent.** Atlas has no mail facility and no paid service was added. The administrator copies the link from the
  UI (shown once at create and resend) and sends it themselves. An SMTP sender can later deliver the same link.
- Accept needs the Keycloak service account (`ATLAS_PROVISION_*`); without it the endpoint answers 503. Installations on an
  external identity provider cannot use invitations until a provisioner for it exists.
- The public accept endpoint has no rate limit of its own; the token's entropy makes guessing infeasible, but an attacker can
  still cause database lookups. Add a limit at the reverse proxy.
- **Demo data (A6) is not built.** Removable demo data needs a tag on every table it touches, and posted ledgers and documents
  are append-only (corrected by reversal, not deleted), so "remove" cannot be exact once demo stock or documents exist.
  Follow-up: demo master data only (products, suppliers, customers) with a `demo` tag column, removable until used.
- Setup runs once per organisation; there is no "change my pack" path. Modules are switched individually under Administration.
- The wizard itself is covered by database tests, not by an end-to-end browser test, because the seeded e2e organisation
  already has a company; the e2e spec covers the checklist and the invitation flow.
