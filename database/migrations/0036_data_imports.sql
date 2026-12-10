-- CSV data import history (ADR 0033): one row per import attempt that reached the commit step. The records themselves are
-- written through the normal domain create functions, so their own audit entries and rules apply.
INSERT INTO permissions (code) VALUES ('import.run') ON CONFLICT DO NOTHING;
-- Admin roles are seeded with every permission ('*') at tenant creation; existing tenants get the new one here.
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT tenant_id, id, 'import.run' FROM roles WHERE name = 'admin' AND standard
ON CONFLICT DO NOTHING;

CREATE TABLE imports (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  entity        text NOT NULL CHECK (entity IN ('suppliers', 'products', 'customers', 'unit-conversions')),
  -- completed: all rows written. rejected: at least one row failed, nothing was written.
  status        text NOT NULL CHECK (status IN ('completed', 'rejected')),
  total_rows    integer NOT NULL CHECK (total_rows >= 0),
  created_rows  integer NOT NULL CHECK (created_rows >= 0),
  skipped_rows  integer NOT NULL CHECK (skipped_rows >= 0),
  error_rows    integer NOT NULL CHECK (error_rows >= 0),
  skip_existing boolean NOT NULL,
  created_by    uuid NOT NULL,
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);
ALTER TABLE imports ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON imports
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON imports TO atlas_app;
