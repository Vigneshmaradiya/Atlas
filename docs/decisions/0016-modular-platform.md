# 0016: Modular launchpad and apps

Status: accepted (design reviewed with the advisor). Amends the structure part of [0005](0005-frontend-stack.md); the tools chosen there stay.

## Context

Atlas must grow into many business modules (procurement and inventory today, then sales, finance and more), each used by
different departments of different organisations, and each organisation must be able to adapt it without forking Atlas.
"Single page" or "multi page" only says how the browser loads screens. It does not give scalability or extensibility.
SAP Fiori is itself one launchpad shell that hosts many separately built apps; what makes it extensible is module boundaries,
a registry, per-tenant enablement and extension points.

## Decision

- **Keep one web app that acts as the launchpad, and make every business area a module.** A module is a folder under
  `apps/web/src/modules/<name>/` with its own routes, pages and API hooks. Modules do not import each other, only the shared
  shell, components and API client.
- **Each module loads on demand** (`React.lazy` per module route), so the build produces one chunk per module and a user only
  downloads modules they open.
- **A manifest describes each module**: id, name, icon, the navigation groups and items it contributes, the permission each
  needs, and its routes. The sidebar, launchpad tiles and command palette are generated from the manifests, so adding a module
  never edits the shell.
- **Per-tenant module enablement lives on the server.** A `tenant_modules` table says which modules an organisation has
  switched on; `/me` returns the enabled module ids; the shell shows only those. The API refuses a disabled module's endpoints,
  so hiding is never the control (the API enforces, as everywhere).
- **Department access is roles.** A role bundles permissions across modules (buyer, approver, storekeeper, later accounts
  clerk); people get roles; role editing and department-shaped custom roles follow in a later step. Permissions stay the unit of
  enforcement.
- **Extension points are named, not ad hoc.** Modules expose the slots described in [0014](0014-extensibility.md) (custom
  fields on forms, grid columns and object pages first; then workflow steps, then organisation-written extensions). A slot is
  declared in the manifest so organisations extend a module through data and configuration, not by editing its code.
- **Not chosen:** a server-rendered multi-page app (a full rewrite, and auth moves from browser OIDC with PKCE to server
  sessions or a backend-for-frontend, with every browser test redone) and one HTML entry per module (a full reload on every
  module switch, and shared shell state duplicated). Neither adds extensibility that the manifest and registry do not.

## Order of work

1. This ADR.
2. Move the existing pages into `modules/` (procurement, inventory, master-data, administration), lazy routes per module,
   navigation generated from manifests. Proof: separate chunks in the build output, existing browser tests unchanged.
3. `tenant_modules` migration, `/me` enabled modules, API guard, an Administration page to switch modules on and off.
4. Role editing, then custom fields (0014 step 1), then the next business module (sales).

## Consequences

Adding a module is a folder plus a manifest plus its backend crate. The shell stays small. A mistake in one module cannot break
another's routes, and its code is not shipped to people who never open it. The cost is one indirection (the manifest) and a
discipline that modules only talk through the shell and the API.

## Revisit when

A module needs to be built and deployed by a different team on its own schedule (then consider module federation or separate
deployables behind the same launchpad), or a public SEO-relevant site is added (build that separately).

## Amendment: enabling modules (step 3)

- Modules are listed in code (`atlas_identity::MODULES`) with an id, whether they are core, what they require and which permission prefixes they own. The ids match the web manifests.
- Core modules (administration, master data) are always on, so nobody can switch off the page that switches modules back on. Procurement requires inventory because receiving posts stock; the API refuses to break a dependency.
- `tenant_modules` stores only what an organisation changed. A missing row means on, so new tenants and new modules start enabled with no seeding step.
- Enforcement is one place: when a request's permissions are loaded, permissions owned by a switched-off module are dropped. Every handler check then refuses with 403, with no per-handler code. `/me` lists the enabled modules so the web app can hide routes and navigation. Data is kept when a module is switched off.
- Switching needs `module.write` (administrators). Changes take the per-tenant advisory lock and write an audit entry in the same transaction.
