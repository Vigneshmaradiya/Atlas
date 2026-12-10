-- Manufacturing foundation (ADR 0036): bills of materials, production orders, completions and their reversals.
-- BOMs, completions, completion lines and reversals are insert-only (no UPDATE/DELETE grant). No compliance claim.
CREATE TABLE boms (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  product_id uuid NOT NULL,
  version    integer NOT NULL CHECK (version > 0),
  note       text CHECK (length(note) <= 200),
  created_by uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, product_id, version),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);

CREATE TABLE bom_lines (
  id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id            uuid NOT NULL REFERENCES tenants (id),
  bom_id               uuid NOT NULL,
  component_product_id uuid NOT NULL,
  -- Per ONE finished unit, in the component's own unit.
  quantity_per         numeric(18, 4) NOT NULL CHECK (quantity_per > 0),
  scrap_percent        numeric(7, 4) NOT NULL DEFAULT 0 CHECK (scrap_percent >= 0 AND scrap_percent < 100),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, bom_id, component_product_id),
  FOREIGN KEY (tenant_id, bom_id) REFERENCES boms (tenant_id, id),
  FOREIGN KEY (tenant_id, component_product_id) REFERENCES products (tenant_id, id)
);

CREATE TABLE production_orders (
  id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id        uuid NOT NULL REFERENCES tenants (id),
  company_id       uuid NOT NULL,
  number           text NOT NULL,
  status           text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'released', 'in_progress', 'completed', 'cancelled')),
  product_id       uuid NOT NULL,
  bom_id           uuid NOT NULL,
  warehouse_id     uuid NOT NULL,
  quantity_planned numeric(18, 4) NOT NULL CHECK (quantity_planned > 0),
  due_date         date,
  created_by       uuid NOT NULL,
  created_at       timestamptz NOT NULL DEFAULT now(),
  released_by      uuid,
  released_at      timestamptz,
  closed_by        uuid,
  closed_at        timestamptz,
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, number),
  FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id),
  FOREIGN KEY (tenant_id, bom_id) REFERENCES boms (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, released_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, closed_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX production_orders_status ON production_orders (tenant_id, status, created_at DESC);

-- The BOM lines copied at creation: a later BOM version never changes an open order.
CREATE TABLE production_order_components (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  order_id      uuid NOT NULL,
  product_id    uuid NOT NULL,
  quantity_per  numeric(18, 4) NOT NULL CHECK (quantity_per > 0),
  scrap_percent numeric(7, 4) NOT NULL CHECK (scrap_percent >= 0 AND scrap_percent < 100),
  UNIQUE (tenant_id, order_id, product_id),
  FOREIGN KEY (tenant_id, order_id) REFERENCES production_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);

-- Which stock reservations an order made. A reservation stays active until it is released or fulfilled.
CREATE TABLE production_order_reservations (
  tenant_id      uuid NOT NULL REFERENCES tenants (id),
  order_id       uuid NOT NULL,
  reservation_id uuid NOT NULL,
  PRIMARY KEY (tenant_id, reservation_id),
  FOREIGN KEY (tenant_id, order_id) REFERENCES production_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, reservation_id) REFERENCES stock_reservations (tenant_id, id)
);
CREATE INDEX production_order_reservations_order ON production_order_reservations (tenant_id, order_id);

CREATE TABLE production_completions (
  id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id            uuid NOT NULL REFERENCES tenants (id),
  order_id             uuid NOT NULL,
  seq                  integer NOT NULL CHECK (seq > 0),
  quantity             numeric(18, 4) NOT NULL CHECK (quantity > 0),
  receipt_warehouse_id uuid NOT NULL,
  created_by           uuid NOT NULL,
  created_at           timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, order_id, seq),
  FOREIGN KEY (tenant_id, order_id) REFERENCES production_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, receipt_warehouse_id) REFERENCES warehouses (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);

-- What a completion took out of the order's warehouse (positive quantity, in the component's unit).
CREATE TABLE production_completion_lines (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  completion_id uuid NOT NULL,
  product_id    uuid NOT NULL,
  quantity      numeric(18, 4) NOT NULL CHECK (quantity > 0),
  UNIQUE (tenant_id, completion_id, product_id),
  FOREIGN KEY (tenant_id, completion_id) REFERENCES production_completions (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);

CREATE TABLE production_completion_reversals (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  completion_id uuid NOT NULL,
  reason        text CHECK (length(reason) <= 200),
  created_by    uuid NOT NULL,
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, completion_id),
  FOREIGN KEY (tenant_id, completion_id) REFERENCES production_completions (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['boms', 'bom_lines', 'production_orders', 'production_order_components', 'production_order_reservations',
                           'production_completions', 'production_completion_lines', 'production_completion_reversals'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
    EXECUTE format('GRANT SELECT, INSERT ON %I TO atlas_app', t);
  END LOOP;
END $$;
GRANT UPDATE (status, released_by, released_at, closed_by, closed_at) ON production_orders TO atlas_app;

INSERT INTO permissions (code) VALUES
  ('bom.read'), ('bom.write'), ('production_order.read'), ('production_order.write'),
  ('production_order.release'), ('production_order.complete')
ON CONFLICT DO NOTHING;

-- Same seed as 0038 plus the production_planner role.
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
    'cost_centre.write', 'budget.write']),
    ('sales_clerk', ARRAY['@read', 'customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm', 'delivery.write']),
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
