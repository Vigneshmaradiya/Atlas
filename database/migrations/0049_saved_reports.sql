-- Reporting layer (ADR 0045): saved report definitions and per-user Home pins.
CREATE TABLE saved_reports (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  owner_id   uuid NOT NULL,
  name       text NOT NULL CHECK (btrim(name) <> '' AND char_length(name) <= 80),
  dataset    text NOT NULL CHECK (char_length(dataset) <= 40),
  definition jsonb NOT NULL CHECK (jsonb_typeof(definition) = 'object' AND length(definition::text) <= 8000),
  chart_type text NOT NULL DEFAULT 'table' CHECK (chart_type IN ('table', 'bar', 'line', 'donut')),
  shared     boolean NOT NULL DEFAULT false,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, owner_id, name),
  FOREIGN KEY (tenant_id, owner_id) REFERENCES users (tenant_id, id)
);

CREATE TABLE report_pins (
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  user_id    uuid NOT NULL,
  report_id  uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, user_id, report_id),
  FOREIGN KEY (tenant_id, user_id) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, report_id) REFERENCES saved_reports (tenant_id, id) ON DELETE CASCADE
);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['saved_reports', 'report_pins'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, DELETE ON saved_reports, report_pins TO atlas_app;
GRANT UPDATE (name, definition, chart_type, shared, updated_at) ON saved_reports TO atlas_app;

INSERT INTO permissions (code) VALUES ('report.read'), ('report.write') ON CONFLICT DO NOTHING;

-- Same seed as 0046 (every grant kept) plus report.write for every standard role but viewer.
-- report.read arrives through @read.
CREATE OR REPLACE FUNCTION atlas_seed_standard_roles(p_tenant uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
  r record;
  v_role uuid;
BEGIN
  FOR r IN SELECT * FROM (VALUES
    ('admin',       ARRAY['*']),
    ('buyer',       ARRAY['@read', 'purchase_order.write', 'supplier.write', 'product.write', 'requisition.write', 'report.write']),
    ('approver',    ARRAY['@read', 'purchase_order.approve', 'requisition.approve', 'stock.post_count', 'report.write']),
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.reserve', 'stock.issue', 'delivery.write', 'report.write']),
    ('accountant',  ARRAY['@read', 'account.write', 'journal.write', 'journal.post', 'period.close',
    'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post',
    'cost_centre.write', 'budget.write',
    'customer_invoice.write', 'customer_invoice.post', 'receipt.write', 'receipt.post', 'posting_rule.write', 'report.write']),
    ('sales_clerk', ARRAY['@read', 'customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm', 'delivery.write', 'customer_invoice.write', 'report.write']),
    ('production_planner', ARRAY['@read', 'bom.write', 'production_order.write', 'production_order.release', 'production_order.complete', 'report.write']),
    ('viewer',      ARRAY['@read'])
  ) AS t(name, grants) LOOP
    INSERT INTO roles (tenant_id, name, standard) VALUES (p_tenant, r.name, true) ON CONFLICT (tenant_id, name) DO NOTHING;
    SELECT id INTO v_role FROM roles WHERE tenant_id = p_tenant AND name = r.name AND standard;
    CONTINUE WHEN v_role IS NULL;
    INSERT INTO role_permissions (tenant_id, role_id, permission_code)
    SELECT p_tenant, v_role, p.code FROM permissions p
    WHERE '*' = ANY (r.grants)
       OR p.code = ANY (r.grants)
       OR ('@read' = ANY (r.grants) AND p.code LIKE '%.read' AND p.code NOT IN ('user.read', 'role.read'))
    ON CONFLICT DO NOTHING;
  END LOOP;
END $$;
SELECT atlas_seed_standard_roles(id) FROM tenants;
