-- Stock valuation (moving average) and the posting engine (ADR 0041). No compliance claim for any country.
-- Value of stock on hand, kept beside the quantity; every movement stores its own signed value (append-only).
ALTER TABLE stock_balances ADD COLUMN value numeric(18, 4) NOT NULL DEFAULT 0 CHECK (value >= 0);
ALTER TABLE stock_movements ADD COLUMN value numeric(18, 4);

-- A journal entry written and posted by the posting engine in the stock movement's own transaction has no second person to
-- post it. The flag is set at insert only; the app role has no UPDATE grant on it. Everything else keeps the rule.
ALTER TABLE journal_entries ADD COLUMN system_generated boolean NOT NULL DEFAULT false;
DO $$
DECLARE n text;
BEGIN
  SELECT conname INTO n FROM pg_constraint
   WHERE conrelid = 'journal_entries'::regclass AND contype = 'c' AND pg_get_constraintdef(oid) LIKE '%posted_by <> created_by%';
  EXECUTE format('ALTER TABLE journal_entries DROP CONSTRAINT %I', n);
END $$;
ALTER TABLE journal_entries ADD CONSTRAINT journal_entries_segregation
  CHECK (posted_by IS NULL OR posted_by <> created_by OR system_generated);

CREATE TABLE posting_rules (
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id         uuid NOT NULL REFERENCES tenants (id),
  company_id        uuid NOT NULL,
  event_kind        text NOT NULL CHECK (event_kind IN
    ('goods_receipt', 'goods_issue_sale', 'goods_issue_production', 'production_receipt', 'stock_adjustment')),
  debit_account_id  uuid NOT NULL,
  credit_account_id uuid NOT NULL,
  currency          text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  updated_by        uuid NOT NULL,
  updated_at        timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, company_id, event_kind),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, debit_account_id) REFERENCES accounts (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, company_id, credit_account_id) REFERENCES accounts (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);

-- Which journal entry a stock document produced. One posting and one reversal per document at most.
CREATE TABLE stock_journal_links (
  id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id        uuid NOT NULL REFERENCES tenants (id),
  company_id       uuid NOT NULL,
  journal_entry_id uuid NOT NULL,
  event_kind       text NOT NULL,
  source_type      text NOT NULL CHECK (source_type IN ('goods_receipt', 'delivery', 'production_completion', 'stock_count')),
  source_id        uuid NOT NULL,
  direction        text NOT NULL CHECK (direction IN ('posting', 'reversal')),
  created_at       timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, journal_entry_id),
  UNIQUE (tenant_id, source_type, source_id, direction),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, journal_entry_id) REFERENCES journal_entries (tenant_id, id)
);

ALTER TABLE posting_rules ENABLE ROW LEVEL SECURITY;
ALTER TABLE stock_journal_links ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON posting_rules
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY tenant_isolation ON stock_journal_links
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- Rules are configuration (changed and removed, always audited); links are append-only.
GRANT SELECT, INSERT, UPDATE, DELETE ON posting_rules TO atlas_app;
GRANT SELECT, INSERT ON stock_journal_links TO atlas_app;

INSERT INTO permissions (code) VALUES ('posting_rule.read'), ('posting_rule.write'), ('valuation.read') ON CONFLICT DO NOTHING;

-- Same seed as 0042 plus posting_rule.write for the accountant (the .read codes arrive through @read).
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
