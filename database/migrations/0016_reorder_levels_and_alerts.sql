INSERT INTO permissions (code) VALUES ('reorder_level.write');

-- Reorder point per warehouse and product (stock is per warehouse since ADR 0008), in the product's unit.
-- Stock at or below the level counts as low.
CREATE TABLE reorder_levels (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  warehouse_id uuid NOT NULL,
  product_id   uuid NOT NULL,
  level        numeric(18, 4) NOT NULL CHECK (level >= 0),
  updated_by   uuid NOT NULL,
  updated_at   timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, warehouse_id, product_id),
  FOREIGN KEY (tenant_id, warehouse_id) REFERENCES warehouses (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);

-- One open alert per (warehouse, product): the partial unique index is what makes the consumer safe to run twice
-- or out of order. The list of what needs reordering is a query over balances and levels, not this table; alerts
-- are the durable record (and the hook for future notifications).
CREATE TABLE stock_alerts (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  company_id    uuid NOT NULL,
  warehouse_id  uuid NOT NULL,
  product_id    uuid NOT NULL,
  quantity      numeric(18, 4) NOT NULL,   -- on hand when opened
  level         numeric(18, 4) NOT NULL,   -- reorder level when opened
  opened_at     timestamptz NOT NULL DEFAULT now(),
  resolved_at   timestamptz,
  UNIQUE (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);
CREATE UNIQUE INDEX stock_alerts_one_open ON stock_alerts (tenant_id, warehouse_id, product_id) WHERE resolved_at IS NULL;

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['reorder_levels', 'stock_alerts'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE ON reorder_levels, stock_alerts TO atlas_app;
