# 0065: Dashboards, saved-report tiles shared with a role

Status: accepted (ship plan S3). Builds on ADR 0045 (saved reports and pins) and ADR 0064 (Ask Atlas). No new query language: a tile is a saved report.

## Decision

1. **Model** (migration 0063). `dashboards` (owner, name unique per owner, optional `shared_role_id`), `dashboard_tiles` (ordered saved reports, at most 12) and
   `dashboard_pins` (one Home dashboard per person). Tenant RLS and composite `(tenant_id, id)` foreign keys as everywhere; a deleted report or dashboard
   removes its tiles and pins, a deleted role makes the dashboard private again.
2. **Sharing is by one role, and never widens access.** Members of the role can open the dashboard and set it as their own Home. The dashboard returns
   each tile's report definition (even if the report itself is not shared), but every tile runs through `/reports/run` as whoever opens it, so a person
   without read permission on a tile's dataset sees that tile's error state, not data. Only the owner edits, adds tiles or deletes (others get 404).
3. **Who can do what.** `report.read` lists and opens; `report.write` creates, edits, shares and deletes (listing roles to share with also needs it).
   Putting a report on a dashboard needs it to be the caller's own or shared.
4. **From an answer.** Ask Atlas saves the answer's report once (reused by "Pin to Home" and "Add to dashboard" on the same answer) and either creates a
   dashboard or appends a tile to one of the caller's.
5. **Home.** The person's Home dashboard is shown on Home above their pinned reports. If a role change hides it, Home simply shows nothing for it.
6. **Refresh.** Tiles load when shown (cached 60 seconds), have a refresh button, and the dashboard has "Refresh all". There is no background refresh.
7. **Audit.** `dashboard.create`, `dashboard.update` (including tile additions) and `dashboard.delete`, in the same transaction. Home pin changes are not audited, like report pins.

## Not done

Free layout (drag, resize), per-tile titles or sizes, sharing with several roles or individuals, scheduled e-mail of a dashboard, and auto-refresh while a page stays open.
