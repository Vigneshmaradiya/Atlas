-- A tenant may own several companies (legal entities). Documents, the stock ledger and numbering now belong
-- to a company, so each company has its own books: its own PO-000001, GR-000001 and its own stock rows.
-- Existing rows are backfilled from the order's company or the warehouse's company.

-- 1. Receipts: company from the order.
ALTER TABLE goods_receipts DISABLE TRIGGER goods_receipts_immutable; -- the backfill must UPDATE history once
ALTER TABLE goods_receipts ADD COLUMN company_id uuid;
UPDATE goods_receipts g SET company_id = po.company_id
  FROM purchase_orders po WHERE po.tenant_id = g.tenant_id AND po.id = g.purchase_order_id;
ALTER TABLE goods_receipts ALTER COLUMN company_id SET NOT NULL;
ALTER TABLE goods_receipts ENABLE TRIGGER goods_receipts_immutable;
ALTER TABLE goods_receipts
  ADD FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  DROP CONSTRAINT goods_receipts_tenant_id_number_key,
  ADD UNIQUE (tenant_id, company_id, number);

-- 2. Order numbers are unique within a company, not the whole tenant.
ALTER TABLE purchase_orders
  DROP CONSTRAINT purchase_orders_tenant_id_number_key,
  ADD UNIQUE (tenant_id, company_id, number);

-- 3. Number sequences per company. Rebuilt from the documents that exist, so no number is reissued.
ALTER TABLE document_sequences DROP CONSTRAINT document_sequences_pkey;
ALTER TABLE document_sequences ADD COLUMN company_id uuid;
INSERT INTO document_sequences (tenant_id, company_id, doc_type, last_value)
  SELECT tenant_id, company_id, 'purchase_order', max(substring(number from '[0-9]+$')::bigint)
  FROM purchase_orders GROUP BY tenant_id, company_id;
INSERT INTO document_sequences (tenant_id, company_id, doc_type, last_value)
  SELECT tenant_id, company_id, 'goods_receipt', max(substring(number from '[0-9]+$')::bigint)
  FROM goods_receipts GROUP BY tenant_id, company_id;
DELETE FROM document_sequences WHERE company_id IS NULL; -- the old tenant-wide counters, now replaced
ALTER TABLE document_sequences
  ALTER COLUMN company_id SET NOT NULL,
  ADD PRIMARY KEY (tenant_id, company_id, doc_type),
  ADD FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id);

-- 4. The ledger and balances are a company's books: company_id must match the warehouse's company.
ALTER TABLE stock_movements DISABLE TRIGGER stock_movements_immutable;
ALTER TABLE stock_movements ADD COLUMN company_id uuid;
UPDATE stock_movements m SET company_id = w.company_id
  FROM warehouses w WHERE w.tenant_id = m.tenant_id AND w.id = m.warehouse_id;
ALTER TABLE stock_movements ALTER COLUMN company_id SET NOT NULL;
ALTER TABLE stock_movements ENABLE TRIGGER stock_movements_immutable;
ALTER TABLE stock_movements
  ADD FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id);
CREATE INDEX stock_movements_company ON stock_movements (tenant_id, company_id, created_at DESC);

ALTER TABLE stock_balances ADD COLUMN company_id uuid;
UPDATE stock_balances b SET company_id = w.company_id
  FROM warehouses w WHERE w.tenant_id = b.tenant_id AND w.id = b.warehouse_id;
ALTER TABLE stock_balances ALTER COLUMN company_id SET NOT NULL;
ALTER TABLE stock_balances
  ADD FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id);
