-- Purchase requisitions (ADR 0021): an internal request to buy, approved, then converted into a draft purchase order.
CREATE TABLE purchase_requisitions (
  id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id       uuid NOT NULL REFERENCES tenants (id),
  number          text NOT NULL,
  status          text NOT NULL DEFAULT 'draft'
                  CHECK (status IN ('draft', 'submitted', 'approved', 'rejected', 'converted', 'cancelled')),
  company_id      uuid NOT NULL,
  warehouse_id    uuid NOT NULL,
  needed_by       date,
  reason          text CHECK (length(reason) <= 500),
  created_by      uuid NOT NULL,
  submitted_at    timestamptz,
  decided_by      uuid,
  decided_at      timestamptz,
  decision_reason text CHECK (length(decision_reason) <= 500),
  -- Set exactly while the requisition is converted; kept here because editing an order draft replaces its lines.
  purchase_order_id uuid,
  created_at      timestamptz NOT NULL DEFAULT now(),
  updated_at      timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, number),
  CHECK ((status = 'converted') = (purchase_order_id IS NOT NULL)),
  CHECK (status NOT IN ('approved', 'rejected', 'converted') OR decided_by IS NOT NULL),
  CHECK (status <> 'rejected' OR btrim(coalesce(decision_reason, '')) <> ''),
  FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, decided_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, purchase_order_id) REFERENCES purchase_orders (tenant_id, id)
);
CREATE INDEX purchase_requisitions_status ON purchase_requisitions (tenant_id, status);

CREATE TABLE purchase_requisition_lines (
  id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id      uuid NOT NULL REFERENCES tenants (id),
  requisition_id uuid NOT NULL,
  line_no        integer NOT NULL CHECK (line_no > 0),
  product_id     uuid NOT NULL,
  -- In the product's own unit.
  quantity       numeric(18, 4) NOT NULL CHECK (quantity > 0),
  notes          text CHECK (length(notes) <= 200),
  UNIQUE (tenant_id, id),
  UNIQUE (requisition_id, line_no),
  UNIQUE (requisition_id, product_id),
  FOREIGN KEY (tenant_id, requisition_id) REFERENCES purchase_requisitions (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);

-- The allowed moves. converted -> approved is only the order being cancelled, and must clear the link.
CREATE FUNCTION pr_status_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF (OLD.status, NEW.status) IN (('draft', 'submitted'), ('draft', 'cancelled'), ('submitted', 'approved'),
       ('submitted', 'rejected'), ('submitted', 'cancelled'), ('approved', 'converted'), ('approved', 'cancelled'))
     OR (OLD.status = 'converted' AND NEW.status = 'approved' AND NEW.purchase_order_id IS NULL) THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'purchase requisition cannot go from % to %', OLD.status, NEW.status;
END $$;
CREATE TRIGGER pr_status_guard BEFORE UPDATE OF status ON purchase_requisitions
  FOR EACH ROW EXECUTE FUNCTION pr_status_guard();

-- Header and lines are editable only in a draft.
CREATE FUNCTION pr_content_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.status <> 'draft' AND (NEW.company_id, NEW.warehouse_id, NEW.needed_by, NEW.reason)
       IS DISTINCT FROM (OLD.company_id, OLD.warehouse_id, OLD.needed_by, OLD.reason) THEN
    RAISE EXCEPTION 'a % purchase requisition cannot be edited', OLD.status;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER pr_content_guard BEFORE UPDATE ON purchase_requisitions
  FOR EACH ROW EXECUTE FUNCTION pr_content_guard();

CREATE FUNCTION pr_lines_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE st text;
BEGIN
  SELECT status INTO st FROM purchase_requisitions
   WHERE id = CASE WHEN TG_OP = 'DELETE' THEN OLD.requisition_id ELSE NEW.requisition_id END;
  IF st = 'draft' THEN
    RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
  END IF;
  RAISE EXCEPTION 'lines of a % purchase requisition are frozen', st;
END $$;
CREATE TRIGGER pr_lines_guard BEFORE INSERT OR UPDATE OR DELETE ON purchase_requisition_lines
  FOR EACH ROW EXECUTE FUNCTION pr_lines_guard();

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['purchase_requisitions', 'purchase_requisition_lines'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE ON purchase_requisitions TO atlas_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON purchase_requisition_lines TO atlas_app;

INSERT INTO permissions (code) VALUES ('requisition.read'), ('requisition.write'), ('requisition.approve') ON CONFLICT DO NOTHING;

-- Same seed as 0019 with the requisition grants: buyers raise them, approvers decide them, every read role sees them.
CREATE OR REPLACE FUNCTION atlas_seed_standard_roles(p_tenant uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
  r record;
  v_role uuid;
BEGIN
  FOR r IN SELECT * FROM (VALUES
    ('admin',       ARRAY['*']),
    ('buyer',       ARRAY['@read', 'purchase_order.write', 'supplier.write', 'product.write', 'requisition.write']),
    ('approver',    ARRAY['@read', 'purchase_order.approve', 'requisition.approve']),
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write']),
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
