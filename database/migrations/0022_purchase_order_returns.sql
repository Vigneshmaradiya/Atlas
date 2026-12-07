-- Send back with a reason (ADR 0017 amendment). Append-only history: a return is never updated or deleted.
CREATE TABLE purchase_order_returns (
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id         uuid NOT NULL REFERENCES tenants (id),
  purchase_order_id uuid NOT NULL,
  returned_by       uuid NOT NULL,
  reason            text NOT NULL CHECK (btrim(reason) <> '' AND char_length(reason) <= 500),
  returned_at       timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, purchase_order_id) REFERENCES purchase_orders (tenant_id, id) ON DELETE CASCADE,
  FOREIGN KEY (tenant_id, returned_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX purchase_order_returns_order ON purchase_order_returns (purchase_order_id, returned_at DESC);
ALTER TABLE purchase_order_returns ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON purchase_order_returns
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON purchase_order_returns TO atlas_app;
