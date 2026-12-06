INSERT INTO permissions (code) VALUES
  ('purchase_order.read'), ('purchase_order.write'), ('purchase_order.approve');

-- Lets a PO reference (tenant, company, warehouse) so its warehouse must belong to its company.
ALTER TABLE warehouses ADD CONSTRAINT warehouses_tenant_company_id_key UNIQUE (tenant_id, company_id, id);

-- Gapless-per-commit document numbers: the row lock taken by the upsert serialises concurrent
-- allocations; a rolled-back transaction gives its number back.
CREATE TABLE document_sequences (
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  doc_type   text NOT NULL CHECK (doc_type ~ '^[a-z_]+$'),
  last_value bigint NOT NULL CHECK (last_value > 0),
  PRIMARY KEY (tenant_id, doc_type)
);

CREATE TABLE purchase_orders (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  number        text NOT NULL,
  status        text NOT NULL DEFAULT 'draft'
                CHECK (status IN ('draft', 'approved', 'partially_received', 'received', 'cancelled')),
  company_id    uuid NOT NULL,
  supplier_id   uuid NOT NULL,
  warehouse_id  uuid NOT NULL,
  currency      text NOT NULL DEFAULT 'INR' CHECK (currency ~ '^[A-Z]{3}$'),
  order_date    date NOT NULL DEFAULT current_date,
  expected_date date,
  notes         text CHECK (length(notes) <= 1000),
  created_by    uuid NOT NULL,
  approved_by   uuid,
  approved_at   timestamptz,
  created_at    timestamptz NOT NULL DEFAULT now(),
  updated_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, number),
  UNIQUE (tenant_id, id),
  CHECK (expected_date IS NULL OR expected_date >= order_date),
  FOREIGN KEY (tenant_id, supplier_id) REFERENCES suppliers (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, approved_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX purchase_orders_status ON purchase_orders (tenant_id, status);
CREATE INDEX purchase_orders_supplier ON purchase_orders (tenant_id, supplier_id);

CREATE TABLE purchase_order_lines (
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id         uuid NOT NULL REFERENCES tenants (id),
  purchase_order_id uuid NOT NULL,
  line_no           integer NOT NULL CHECK (line_no > 0),
  product_id        uuid NOT NULL,
  quantity          numeric(18, 4) NOT NULL CHECK (quantity > 0),
  unit_price        numeric(18, 4) NOT NULL CHECK (unit_price >= 0),
  -- Money is rounded to 2 places per line (half away from zero); the PO total is the sum of these.
  line_total        numeric(18, 2) GENERATED ALWAYS AS (round(quantity * unit_price, 2)) STORED,
  -- Updated by goods receipts; the CHECK is the database's own over-receipt guard.
  received_quantity numeric(18, 4) NOT NULL DEFAULT 0 CHECK (received_quantity >= 0 AND received_quantity <= quantity),
  UNIQUE (purchase_order_id, line_no),
  UNIQUE (purchase_order_id, product_id),
  FOREIGN KEY (tenant_id, purchase_order_id) REFERENCES purchase_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);

-- Status can only move along the allowed edges, whatever the application does.
CREATE FUNCTION po_status_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.status = OLD.status THEN RETURN NEW; END IF;
  IF (OLD.status, NEW.status) IN (
       ('draft', 'approved'), ('draft', 'cancelled'),
       ('approved', 'partially_received'), ('approved', 'received'), ('approved', 'cancelled'),
       ('partially_received', 'received')) THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'purchase order cannot go from % to %', OLD.status, NEW.status;
END $$;
CREATE TRIGGER po_status_guard BEFORE UPDATE OF status ON purchase_orders
  FOR EACH ROW EXECUTE FUNCTION po_status_guard();

-- Lines are editable only while the order is a draft; afterwards only received_quantity may move.
CREATE FUNCTION po_lines_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE st text;
BEGIN
  SELECT status INTO st FROM purchase_orders
   WHERE id = CASE WHEN TG_OP = 'DELETE' THEN OLD.purchase_order_id ELSE NEW.purchase_order_id END;
  IF st = 'draft' THEN
    RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
  END IF;
  -- line_total is generated after BEFORE triggers run, so it is left out of the comparison.
  IF TG_OP = 'UPDATE'
     AND to_jsonb(NEW) - 'received_quantity' - 'line_total' = to_jsonb(OLD) - 'received_quantity' - 'line_total' THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'lines of a % purchase order are frozen', st;
END $$;
CREATE TRIGGER po_lines_guard BEFORE INSERT OR UPDATE OR DELETE ON purchase_order_lines
  FOR EACH ROW EXECUTE FUNCTION po_lines_guard();

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['document_sequences', 'purchase_orders', 'purchase_order_lines'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE ON document_sequences, purchase_orders TO atlas_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON purchase_order_lines TO atlas_app;
