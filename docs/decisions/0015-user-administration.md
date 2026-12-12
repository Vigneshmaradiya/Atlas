# 0015: User administration and identity provisioning

Status: superseded by 0051 (accepted earlier; design reviewed with the advisor)

## Decision

- **The identity provider owns credentials and the account lifecycle. Atlas owns tenant membership, roles and active status.**
  Signing in is the provider's job; what a person can do is Atlas's job. This is how SAP splits Identity Authentication from
  role collections, and it keeps `users(issuer, subject)` neutral to the provider.
- **Now:** Atlas creates accounts in the bundled Keycloak through its Admin API, using a confidential service-account client that
  holds only `manage-users`, `view-users` and `query-users`, never `realm-admin`. The existing `reqwest` (rustls) in the identity
  crate is reused; no new dependency.
- **Later (deferred):** an external provider (Okta, Entra) by invitation with a verified email, or by SCIM. Trigger: the first
  deployment that cannot use the bundled Keycloak.
- **Unconfigured provisioning:** creating a user returns 503 "provisioning not configured" and the API still starts, so a
  self-hoster on an external provider keeps working.

## Security constraints

- `manage-users` covers the whole realm, including other tenants' people. So Atlas **never acts on an identity its caller's tenant does
  not own**: every read, reset or disable first resolves the subject from a `users` row inside `begin_tenant`, and a provider user id is
  never accepted from the client. On create, an email or username that already exists in the provider is refused with 409, never
  reused, so one tenant's admin cannot take over another tenant's account.
- **Order of operations:** create the provider account (temporary password, required action to change it), then insert the `users`
  row, the role links and the audit entry in one tenant transaction. If the database step fails, the provider account is orphaned and has
  no Atlas access: it fails closed. The temporary password is shown once and is never logged or audited.
- **Deactivate, never delete:** audit entries reference user ids. `users.active` is added and `find_user` refuses inactive users.
  Permissions are read on every request, so a deactivation or role change applies at once.
- **No privilege escalation:** admin actions need `user.read` / `user.write` (`role.read` now, `role.write` later). A person may assign
  only roles whose permissions are a subset of their own, cannot change their own roles or deactivate themselves, and the last active
  administrator cannot be removed (a row lock makes two admins demoting each other at the same moment safe).
- Create uses an idempotency key, like other mutations. RLS and composite `(tenant_id, id)` foreign keys stay; `atlas_app` gains only the
  narrow write grants it needs on `users` and `user_roles`.

## Roles

A tenant gets standard roles from one function (`atlas_seed_standard_roles`): administrator, buyer, approver, storekeeper and viewer,
each a fixed permission set. Editing roles and their permissions is a later step (`role.write`).

## Dev and CI notes

Keycloak imports a realm only when it does not exist yet, so realm changes reach the dev container only when it is recreated; CI starts
fresh. The service-account secret in the realm file is a dev-only value and is labelled as such.

## Not built

External provider binding and SCIM, role editing, email invitations (needs SMTP), password and MFA policy screens, session listing.

## Amendment: custom roles

- The five standard roles (admin, buyer, approver, storekeeper, viewer) are read-only and marked `standard`. Migrations re-seed them, and the seed only adds, so an edited standard role would quietly get permissions back. To customise one, create a custom role with the permissions you want.
- Custom roles are created, edited and deleted with `role.write`. Creating or editing needs every permission in the role to be one the caller's own roles grant; editing also needs the role's current permissions to be within the caller's grants, so nobody can edit what they could not have granted.
- Nobody edits or deletes a role they hold, and a role someone holds cannot be deleted. After any role change at least one active administrator must remain.
- Custom roles do not pick up permissions added to the platform later, which keeps access least-privilege. An administrator adds them on purpose.
- Every change is audited with the permissions added and removed.
