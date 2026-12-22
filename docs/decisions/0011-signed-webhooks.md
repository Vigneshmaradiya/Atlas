# 0011: Signed webhooks

Status: accepted. First outward-facing integration surface, so it is decided before it is built. Built: migration 0024, `atlas-webhooks`, worker send loop, API (`/webhook-endpoints`, `/webhook-events`, deliveries and retry) and the Administration > Webhooks screen.

## Context

Atlas already writes business events to the outbox in the same transaction as the change (ADR on reliability), and a worker
delivers them at least once to in-process handlers. Organisations want to be told about those events elsewhere (a chat
channel, their own system) without polling the API.

## Decision

- **An endpoint is data**: `webhook_endpoints` (tenant, url, event types, active, secret, created_by), tenant-scoped with RLS
  and a composite `(tenant_id, id)` key. Managing endpoints needs a new permission, `webhook.manage`; every create, change,
  secret rotation and switch-off is audited in the same transaction.
- **Only a published catalogue of events leaves Atlas.** Internal events (`stock.moved`, `stock.recheck`) never do. The first
  catalogue is `purchase_order.approved` (a new outbox event written at final approval), `goods_receipt.posted` and `goods_receipt.reversed`; each is delivered as an envelope
  `{ id, type, created_at, data }` where `data` is built for outsiders, never the raw outbox payload. A new public event is a
  deliberate code change.
- **Fan-out is separate from sending.** The existing outbox handler only writes one `webhook_deliveries` row per matching
  endpoint (unique on `(endpoint_id, event_id)`, so redelivery of the outbox event cannot double-send) and finishes. A second
  loop in the worker sends due deliveries. This gives webhooks their own retry clock: attempt 1 at once, then 1 min, 5 min,
  30 min, 2 h, 6 h, then the delivery is marked `failed` and stays visible. The outbox's own fast retry would hammer a down endpoint.
- **Signing**: header `Atlas-Signature: t=<unix seconds>,v1=<hex HMAC-SHA256(secret, "<t>.<body>")>`, plus `Atlas-Event-Id`
  (the receiver's dedupe key: delivery is at least once) and `Atlas-Event-Type`. The timestamp is inside the signed text so a
  receiver can reject old replays. Compared by the receiver in constant time; documented with a short verification example.
- **Secret**: `whsec_` + 32 random bytes (hex), created by the server, **shown once** at creation and at rotation, never returned
  again. Rotation replaces it at once (no overlap window in v1). It must be readable by the worker to sign, so it is stored
  as-is, protected by RLS and by never appearing in API responses or audit entries. Encryption at rest needs key management
  and is a separate decision; this is a known limit.
- **Outbound safety (SSRF)**: https only (plain http to `localhost` only when `ATLAS_WEBHOOKS_ALLOW_HTTP=1`, for development
  and tests). The destination host is resolved at send time and refused when any address is loopback, private, link-local
  (including 169.254.169.254), unspecified or multicast. No redirects, 5 s connect+response timeout, request body capped,
  only the first 1 KB of a response kept for the delivery log. Checked at send time, not only when saved, because DNS can change.
- **Health**: 20 consecutive failed deliveries switch an endpoint off (`active = false`, audited as system action); an
  administrator switches it back on. A 2xx response is success; anything else (including 3xx) is a failure.
- **Dependencies**: `reqwest` (already used by the identity crate, same features) for sending; `hmac` and `sha2`
  (already in the lockfile through other crates) as direct dependencies of a new `atlas-webhooks` platform crate. No other new dependency.
- **Delivery log**: `webhook_deliveries` (status, attempts, next attempt, response status, short error) is append-then-update
  state, never deleted by the application; a retention job can come later. It is visible to `webhook.manage` holders, with a
  manual "send again" for failed ones.

## Out of scope for the first version

Inbound webhooks, per-endpoint secrets overlap on rotation, payload versions chosen per endpoint, filtering by field,
batching, mutual TLS, encrypting secrets at rest.

## Order of work

1. This ADR. 2. Migration, domain code, signing and send loop with Rust tests (a local test server). 3. API and OpenAPI.
4. Admin screen: endpoints, one-time secret, delivery log, send again.
