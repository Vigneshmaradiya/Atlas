# 0026: Saved grid views on the server

Status: accepted. Lists (DataGrid) let a person choose which columns show. That choice used to vanish with the browser; it now
can be saved by name and follows the person to any browser.

## Decision

- **Table `saved_views`** (migration 0031): `tenant_id`, `user_id`, `grid_key`, `name`, `state jsonb`. Unique per
  `(tenant_id, user_id, grid_key, name)`; composite FK `(tenant_id, user_id)` to `users`; RLS like every tenant table.
- **Own views only.** Every query filters on the caller's user id. Someone else's view id answers 404, not 403, so its
  existence is not revealed.
- **No permission code.** Any signed-in user manages their own views. They hold no business data and grant nothing.
- **State is opaque and small.** The server checks only "JSON object, at most 4000 characters" (also a CHECK constraint); the
  grid decides the content. Today it is `{ "hidden": [column ids] }`. Names are 1 to 60 characters, grid keys are lowercase
  slugs (the grid's caption).
- **API.** `GET /saved-views?grid_key=`, `PUT /saved-views` (create or replace by name), `DELETE /saved-views/{id}`. Saving and
  deleting write an audit entry in the same transaction.
- **Browser storage stays as a fallback.** If the server cannot be reached the grid reads and writes `localStorage`
  (`atlas-views:<grid>`); when the server is reachable again, browser-only views are uploaded once and the local copy removed.
- **Code home.** `atlas_administration::saved_views` (per-person settings, next to user administration). No new dependency.

## Not in this version

Sort order and filters in a view, shared or default views, renaming, a per-person cap on how many views exist, and
the row-density setting (still browser-only).
