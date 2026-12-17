-- A person's own signature image (ADR 0060): a scanned or drawn picture printed on documents they prepared or approved.
-- Not a qualified electronic signature. One row per user; only that user sets or removes it (enforced in Rust).
CREATE TABLE user_signatures (
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  user_id      uuid NOT NULL,
  content_type text NOT NULL CHECK (content_type IN ('image/png', 'image/jpeg')),
  bytes        bytea NOT NULL CHECK (octet_length(bytes) BETWEEN 1 AND 204800),
  updated_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, user_id),
  FOREIGN KEY (tenant_id, user_id) REFERENCES users (tenant_id, id)
);
ALTER TABLE user_signatures ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON user_signatures
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE, DELETE ON user_signatures TO atlas_app;
