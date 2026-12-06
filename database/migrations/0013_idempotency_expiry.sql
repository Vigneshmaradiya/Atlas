-- Idempotency keys are only meaningful for a retry window. After `expires_at` the key is forgotten:
-- `claim` removes an expired key before claiming, and `purge_expired` clears them in bulk.
ALTER TABLE idempotency_keys
  ADD COLUMN expires_at timestamptz NOT NULL DEFAULT now() + interval '7 days';
CREATE INDEX idempotency_keys_expiry ON idempotency_keys (expires_at);
-- Existing rows get 7 days from the migration, which is the same as a fresh key.
GRANT DELETE ON idempotency_keys TO atlas_app;
