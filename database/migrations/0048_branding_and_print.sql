-- Branding and print texts (ADR 0044): one row per organisation, the logo apart so reads stay small, and the
-- legal text that prints under each kind of document. Settings, not ledgers: rows are updated and deleted in place,
-- and every change writes an audit entry in the same transaction.
CREATE TABLE branding (
  tenant_id          uuid PRIMARY KEY REFERENCES tenants (id),
  legal_name         text NOT NULL DEFAULT '' CHECK (char_length(legal_name) <= 200),
  address_lines      text NOT NULL DEFAULT '' CHECK (char_length(address_lines) <= 600),
  tax_number         text NOT NULL DEFAULT '' CHECK (char_length(tax_number) <= 100),
  footer_text        text NOT NULL DEFAULT '' CHECK (char_length(footer_text) <= 500),
  accent_colour      text NOT NULL DEFAULT '#1f4e79' CHECK (accent_colour ~ '^#[0-9a-f]{6}$'),
  show_logo_in_shell boolean NOT NULL DEFAULT false,
  updated_by         uuid NOT NULL,
  updated_at         timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);

CREATE TABLE branding_logos (
  tenant_id    uuid PRIMARY KEY REFERENCES tenants (id),
  content_type text NOT NULL CHECK (content_type IN ('image/png', 'image/jpeg', 'image/webp', 'image/svg+xml')),
  bytes        bytea NOT NULL CHECK (octet_length(bytes) BETWEEN 1 AND 524288),
  updated_by   uuid NOT NULL,
  updated_at   timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);

CREATE TABLE branding_doc_texts (
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  doc_type   text NOT NULL CHECK (doc_type IN ('purchase_order', 'quotation', 'sales_order', 'delivery', 'customer_invoice',
                                               'supplier_invoice', 'journal_entry', 'production_order', 'customer_statement')),
  body       text NOT NULL CHECK (char_length(body) BETWEEN 1 AND 2000),
  updated_by uuid NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, doc_type),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['branding', 'branding_logos', 'branding_doc_texts'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE, DELETE ON branding, branding_logos, branding_doc_texts TO atlas_app;

INSERT INTO permissions (code) VALUES ('branding.read'), ('branding.write') ON CONFLICT DO NOTHING;

-- Same seed as 0046 (every grant kept). branding.read arrives through @read; branding.write only through admin's '*'.
CREATE OR REPLACE FUNCTION atlas_seed_standard_roles(p_tenant uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
  r record;
  v_role uuid;
BEGIN
  FOR r IN SELECT * FROM (VALUES
    ('admin',       ARRAY['*']),
    ('buyer',       ARRAY['@read', 'purchase_order.write', 'supplier.write', 'product.write', 'requisition.write']),
    ('approver',    ARRAY['@read', 'purchase_order.approve', 'requisition.approve', 'stock.post_count']),
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.reserve', 'stock.issue', 'delivery.write']),
    ('accountant',  ARRAY['@read', 'account.write', 'journal.write', 'journal.post', 'period.close',
    'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post',
    'cost_centre.write', 'budget.write',
    'customer_invoice.write', 'customer_invoice.post', 'receipt.write', 'receipt.post', 'posting_rule.write']),
    ('sales_clerk', ARRAY['@read', 'customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm', 'delivery.write', 'customer_invoice.write']),
    ('production_planner', ARRAY['@read', 'bom.write', 'production_order.write', 'production_order.release', 'production_order.complete']),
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
