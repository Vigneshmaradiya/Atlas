# 0049: Role spaces

Status: accepted for the foundation slice (product plan M1), by the product owner's instruction. Builds on [0016](0016-modular-platform.md) (module manifests) and [0020](0020-sap-style-module-map.md).

## Context

The owner's goal: a person who signs in sees only the modules and things of their own work, so each team uses Atlas as its own
system. Before this, the sidebar hid items the user could not read and Home was role-aware, but every built-in role may *read*
nearly everything (`@read` in `atlas_seed_standard_roles`), so a buyer still saw a long menu of Accounting and Production.

## Decision

- **A space is a named work area**: Buying, Selling, Warehouse, Accounting, Production, Controlling, Reports, Administration.
  It is defined in code, not in the database. Each module manifest's nav group declares a `space`; an item may override it with
  one or several (Products is in Buying, Selling and Warehouse; Deliveries in Selling and Warehouse). No migration.
- **Which spaces a person gets** (`apps/web/src/shell/spaces.ts`, a pure function `accessFor`):
  an app is usable when its module is on for the organisation and its permission is held. A space appears when it has a usable
  app **and** the person holds one of the space's `works` permissions (write, post, approve and similar). Reading alone does not
  count, otherwise every role would see every space. Someone who holds no work permission at all (a viewer) gets every space
  they can read. The `works` lists are deliberately narrow where roles overlap (the sales clerk's `delivery.write` and
  `customer_invoice.write` do not put them in Warehouse or Accounting).
- **Shell.** A Space switcher (a native select, so keyboard and screen readers work) sits in the top bar when there are two or
  more spaces. Each space has its own landing page on Home with its figures, its share of My work, its quick-create buttons and
  its apps, reusing the Home components. One space: Home opens straight into it. Several: Home is the Overview (what existed
  before) plus a tile per space. The sidebar shows only the active space's sections plus an "All apps" button for everything the
  person may use. Opening a page of another space switches to it. The choice is remembered per user in `localStorage`
  (`atlas.space`, a map of user id to space). The plain value `all` forces the Overview for everyone: the e2e login sets it so
  existing specs keep seeing every link.
- **Explaining access.** Administration > Roles gains "What this role sees" (spaces and apps for the chosen role) and
  Administration > Users gains "Effective access" per person, which also lists each app they do not get with the reason: the
  missing permission code, or the organisation's switched-off module. Both are computed in the browser from `GET /roles`,
  `GET /me` and the manifests; there is no new endpoint.
- **Not security.** Spaces only choose what to show. The API still enforces every permission (ADR 0016).

## Consequences

- Menu clutter is fixed structurally: a new module only declares its `space` and appears where it belongs.
- The sidebar now also hides apps of a module the organisation has switched off (routes already did).
- Space membership is a heuristic over permission codes. A custom role that only reads sees every readable space; a new
  permission must be added to a space's `works` list to count. A test (`apps/web/e2e/spaces.spec.ts`) pins the built-in roles.
- Not done: an admin-editable space layout, per-space theming, and spaces for the supplier and customer portals (plan K2, K3).
