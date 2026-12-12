-- Generic Idempotency-Key for create endpoints (ADR 0050). The existing idempotency_keys table (RLS, expiry, DELETE grant)
-- also stores the response, so a repeat of the same request returns the same status and body.
ALTER TABLE idempotency_keys
  ADD COLUMN response_status smallint,
  ADD COLUMN response_body   jsonb;
