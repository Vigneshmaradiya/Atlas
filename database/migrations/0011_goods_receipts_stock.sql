-- Goods receipts, the stock ledger and balance projection, idempotency keys and the outbox.

INSERT INTO permissions (code) VALUES ('goods_receipt.write'), ('stock.read') ON CONFLICT DO NOTHING;

-- Receipt lines reference PO lines by (tenant, id), like every other tenant-scoped foreign key.
ALTER TABLE purchase_order_lines ADD CONSTRAINT purchase_order_lines_tenant_id_key UNIQUE (tenant_id, id);

-- Reusable guard: tables that are history can never be edited or deleted, even by the owner role.
CREATE FUNCTION forbid_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION '% is append-only', TG_TABLE_NAME; END $$;

-- A receipt is a document: one delivery against one purchase order.
CREATE TABLE goods_receipts (
  id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id          uuid NOT NULL REFERENCES tenants (id),
  number             text NOT NULL,
  purchase_order_id  uuid NOT NULL,
  warehouse_id       uuid NOT NULL,
  notes              text CHECK (length(notes) <= 1000),
  received_by        uuid NOT NULL,
  received_at        timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, number),
  FOREIGN KEY (tenant_id, purchase_order_id) REFERENCES purchase_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, warehouse_id) REFERENCES warehouses (tenant_id, id),
  FOREIGN KEY (tenant_id, received_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX goods_receipts_po ON goods_receipts (tenant_id, purchase_order_id);

-- Quantities are in the product's own (stock) unit.
CREATE TABLE goods_receipt_lines (
  id                      uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id               uuid NOT NULL REFERENCES tenants (id),
  goods_receipt_id        uuid NOT NULL,
  purchase_order_line_id  uuid NOT NULL,
  product_id              uuid NOT NULL,
  quantity                numeric(18, 4) NOT NULL CHECK (quantity > 0),
  UNIQUE (tenant_id, goods_receipt_id, purchase_order_line_id),
  FOREIGN KEY (tenant_id, goods_receipt_id) REFERENCES goods_receipts (tenant_id, id),
  FOREIGN KEY (tenant_id, purchase_order_line_id) REFERENCES purchase_order_lines (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);

-- The ledger: the historical source of truth for stock. Signed quantity (+ in, - out), never edited.
CREATE TABLE stock_movements (
  id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id      uuid NOT NULL REFERENCES tenants (id),
  product_id     uuid NOT NULL,
  warehouse_id   uuid NOT NULL,
  quantity       numeric(18, 4) NOT NULL CHECK (quantity <> 0),
  movement_type  text NOT NULL CHECK (movement_type IN ('receipt', 'reversal', 'adjustment')),
  source_type    text NOT NULL CHECK (btrim(source_type) <> ''),
  source_id      uuid NOT NULL,
  created_by     uuid NOT NULL,
  created_at     timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id),
  FOREIGN KEY (tenant_id, warehouse_id) REFERENCES warehouses (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX stock_movements_product ON stock_movements (tenant_id, product_id, created_at DESC);
CREATE INDEX stock_movements_source ON stock_movements (tenant_id, source_type, source_id);

-- The projection: fast reads of "how much is where". Always equal to the sum of the ledger.
CREATE TABLE stock_balances (
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  product_id   uuid NOT NULL,
  warehouse_id uuid NOT NULL,
  quantity     numeric(18, 4) NOT NULL CHECK (quantity >= 0),
  updated_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, product_id, warehouse_id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id),
  FOREIGN KEY (tenant_id, warehouse_id) REFERENCES warehouses (tenant_id, id)
);

-- One row per retry-safe request. `request` is compared as JSON, so reusing a key with a different
-- body is detected. The row commits or rolls back with the work it protects.
CREATE TABLE idempotency_keys (
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  scope        text NOT NULL,
  key          text NOT NULL CHECK (key ~ '^[A-Za-z0-9_.:-]{1,64}$'),
  request      jsonb NOT NULL,
  resource_id  uuid,
  created_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, scope, key)
);

-- Events written in the same transaction as the change; a worker (later) publishes them.
CREATE TABLE outbox_events (
  id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id      uuid NOT NULL REFERENCES tenants (id),
  event_type     text NOT NULL CHECK (btrim(event_type) <> ''),
  aggregate_type text NOT NULL,
  aggregate_id   uuid NOT NULL,
  payload        jsonb NOT NULL DEFAULT '{}',
  created_at     timestamptz NOT NULL DEFAULT now(),
  published_at   timestamptz
);
CREATE INDEX outbox_unpublished ON outbox_events (created_at) WHERE published_at IS NULL;

CREATE TRIGGER goods_receipts_immutable BEFORE UPDATE OR DELETE ON goods_receipts
  FOR EACH ROW EXECUTE FUNCTION forbid_change();
CREATE TRIGGER goods_receipt_lines_immutable BEFORE UPDATE OR DELETE ON goods_receipt_lines
  FOR EACH ROW EXECUTE FUNCTION forbid_change();
CREATE TRIGGER stock_movements_immutable BEFORE UPDATE OR DELETE ON stock_movements
  FOR EACH ROW EXECUTE FUNCTION forbid_change();

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['goods_receipts', 'goods_receipt_lines', 'stock_movements', 'stock_balances', 'idempotency_keys', 'outbox_events'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT ON goods_receipts, goods_receipt_lines, stock_movements, outbox_events TO atlas_app;
GRANT SELECT, INSERT, UPDATE ON stock_balances, idempotency_keys TO atlas_app;
-- The outbox worker will need UPDATE (published_at); granted when the worker exists.
