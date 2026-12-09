-- Stock counts (ADR 0023): count a warehouse, post the variances as adjustment movements.
CREATE TABLE stock_counts (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  number       text NOT NULL,
  status       text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'posted', 'cancelled')),
  company_id   uuid NOT NULL,
  warehouse_id uuid NOT NULL,
  reason       text CHECK (length(reason) <= 500),
  created_by   uuid NOT NULL,
  created_at   timestamptz NOT NULL DEFAULT now(),
  posted_by    uuid,
  posted_at    timestamptz,
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, number),
  CHECK ((status = 'posted') = (posted_by IS NOT NULL)),
  FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, posted_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX stock_counts_status ON stock_counts (tenant_id, status);

CREATE TABLE stock_count_lines (
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id         uuid NOT NULL REFERENCES tenants (id),
  count_id          uuid NOT NULL,
  line_no           integer NOT NULL CHECK (line_no > 0),
  product_id        uuid NOT NULL,
  -- What the books said when the count was opened, in the product's own unit.
  expected_quantity numeric(18, 4) NOT NULL CHECK (expected_quantity >= 0),
  counted_quantity  numeric(18, 4) CHECK (counted_quantity >= 0),
  UNIQUE (count_id, line_no),
  UNIQUE (count_id, product_id),
  FOREIGN KEY (tenant_id, count_id) REFERENCES stock_counts (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);

CREATE FUNCTION sc_status_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.status = 'open' AND NEW.status IN ('posted', 'cancelled') THEN RETURN NEW; END IF;
  RAISE EXCEPTION 'stock count cannot go from % to %', OLD.status, NEW.status;
END $$;
CREATE TRIGGER sc_status_guard BEFORE UPDATE OF status ON stock_counts
  FOR EACH ROW EXECUTE FUNCTION sc_status_guard();

-- Outside an open count nothing about the document changes, and lines are never added or removed after it opens.
CREATE FUNCTION sc_content_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.status <> 'open' AND (NEW.company_id, NEW.warehouse_id, NEW.reason, NEW.number)
       IS DISTINCT FROM (OLD.company_id, OLD.warehouse_id, OLD.reason, OLD.number) THEN
    RAISE EXCEPTION 'a % stock count cannot be edited', OLD.status;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER sc_content_guard BEFORE UPDATE ON stock_counts
  FOR EACH ROW EXECUTE FUNCTION sc_content_guard();

CREATE FUNCTION sc_lines_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE st text;
BEGIN
  SELECT status INTO st FROM stock_counts
   WHERE id = CASE WHEN TG_OP = 'DELETE' THEN OLD.count_id ELSE NEW.count_id END;
  IF st = 'open' AND (TG_OP <> 'UPDATE' OR (NEW.product_id, NEW.expected_quantity, NEW.line_no) IS NOT DISTINCT FROM (OLD.product_id, OLD.expected_quantity, OLD.line_no)) THEN
    RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
  END IF;
  RAISE EXCEPTION 'lines of a % stock count cannot be changed this way', st;
END $$;
CREATE TRIGGER sc_lines_guard BEFORE INSERT OR UPDATE OR DELETE ON stock_count_lines
  FOR EACH ROW EXECUTE FUNCTION sc_lines_guard();

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['stock_counts', 'stock_count_lines'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE ON stock_counts TO atlas_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON stock_count_lines TO atlas_app;

INSERT INTO permissions (code) VALUES ('stock.count'), ('stock.post_count') ON CONFLICT DO NOTHING;

-- Same seed as 0026 with the count grants.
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
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count']),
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
