-- Stock reservations and issues (ADR 0025).
ALTER TABLE stock_movements DROP CONSTRAINT stock_movements_movement_type_check;
ALTER TABLE stock_movements ADD CONSTRAINT stock_movements_movement_type_check
  CHECK (movement_type IN ('receipt', 'reversal', 'adjustment', 'transfer', 'issue'));

CREATE TABLE stock_reservations (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  number       text NOT NULL,
  status       text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'fulfilled', 'released')),
  company_id   uuid NOT NULL,
  warehouse_id uuid NOT NULL,
  product_id   uuid NOT NULL,
  -- In the product's own unit.
  quantity     numeric(18, 4) NOT NULL CHECK (quantity > 0),
  reference    text NOT NULL CHECK (btrim(reference) <> '' AND length(reference) <= 200),
  needed_by    date,
  created_by   uuid NOT NULL,
  created_at   timestamptz NOT NULL DEFAULT now(),
  closed_by    uuid,
  closed_at    timestamptz,
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, number),
  CHECK ((status = 'active') = (closed_by IS NULL)),
  FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, closed_by) REFERENCES users (tenant_id, id)
);
-- The sum of active reservations per product and warehouse is read on every stock list.
CREATE INDEX stock_reservations_active ON stock_reservations (tenant_id, product_id, warehouse_id) WHERE status = 'active';
CREATE INDEX stock_reservations_status ON stock_reservations (tenant_id, status, created_at DESC);

CREATE FUNCTION rs_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.status <> 'active' THEN
    RAISE EXCEPTION 'a % stock reservation cannot be changed', OLD.status;
  END IF;
  IF (NEW.company_id, NEW.warehouse_id, NEW.product_id, NEW.quantity, NEW.reference, NEW.needed_by, NEW.number)
       IS DISTINCT FROM (OLD.company_id, OLD.warehouse_id, OLD.product_id, OLD.quantity, OLD.reference, OLD.needed_by, OLD.number) THEN
    RAISE EXCEPTION 'a stock reservation is not edited; release it and make a new one';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER rs_guard BEFORE UPDATE ON stock_reservations FOR EACH ROW EXECUTE FUNCTION rs_guard();

ALTER TABLE stock_reservations ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON stock_reservations
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE ON stock_reservations TO atlas_app;

INSERT INTO permissions (code) VALUES ('stock.reserve'), ('stock.issue') ON CONFLICT DO NOTHING;

-- Same seed as 0027 with the reservation grants.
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
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.reserve', 'stock.issue']),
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
