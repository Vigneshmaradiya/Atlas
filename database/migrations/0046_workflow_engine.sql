-- Workflow engine (ADR 0042): approval workflows as versioned data per tenant and document type.
-- No active definition for a type means the old behaviour (ADR 0017 / 0027) runs unchanged.
CREATE TABLE workflow_definitions (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  doc_type   text NOT NULL CHECK (doc_type IN ('purchase_order', 'requisition', 'supplier_invoice', 'sales_order', 'customer_invoice', 'journal_entry')),
  version    integer NOT NULL CHECK (version > 0),
  status     text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'retired')),
  created_by uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  retired_at timestamptz,
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, doc_type, version),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);
-- At most one live version per document type.
CREATE UNIQUE INDEX workflow_definitions_one_active ON workflow_definitions (tenant_id, doc_type) WHERE status = 'active';

CREATE TABLE workflow_steps (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  definition_id uuid NOT NULL,
  step_no       integer NOT NULL CHECK (step_no > 0),
  name          text NOT NULL DEFAULT '' CHECK (char_length(name) <= 80),
  -- Condition: the amount is at least min_amount (in currency); both or neither.
  min_amount    numeric(18, 2) CHECK (min_amount >= 0),
  currency      text CHECK (currency ~ '^[A-Z]{3}$'),
  company_id    uuid,
  warehouse_id  uuid,
  approver_kind text NOT NULL CHECK (approver_kind IN ('role', 'user')),
  role_id       uuid,
  user_id       uuid,
  mode          text NOT NULL DEFAULT 'any' CHECK (mode IN ('any', 'all')),
  UNIQUE (tenant_id, definition_id, step_no),
  CHECK ((min_amount IS NULL) = (currency IS NULL)),
  CHECK ((approver_kind = 'role' AND role_id IS NOT NULL AND user_id IS NULL)
      OR (approver_kind = 'user' AND user_id IS NOT NULL AND role_id IS NULL AND mode = 'any')),
  FOREIGN KEY (tenant_id, definition_id) REFERENCES workflow_definitions (tenant_id, id),
  FOREIGN KEY (tenant_id, role_id) REFERENCES roles (tenant_id, id),
  FOREIGN KEY (tenant_id, user_id) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, warehouse_id) REFERENCES warehouses (tenant_id, id)
);

-- One document under one definition version. `context` is the snapshot conditions are matched against.
CREATE TABLE workflow_instances (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  doc_type      text NOT NULL,
  doc_id        uuid NOT NULL,
  definition_id uuid NOT NULL,
  version       integer NOT NULL,
  creator_id    uuid NOT NULL,
  context       jsonb NOT NULL,
  status        text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected', 'voided')),
  created_at    timestamptz NOT NULL DEFAULT now(),
  closed_at     timestamptz,
  UNIQUE (tenant_id, id),
  FOREIGN KEY (tenant_id, definition_id) REFERENCES workflow_definitions (tenant_id, id),
  FOREIGN KEY (tenant_id, creator_id) REFERENCES users (tenant_id, id)
);
CREATE UNIQUE INDEX workflow_instances_one_live ON workflow_instances (tenant_id, doc_type, doc_id) WHERE status IN ('pending', 'approved');

-- Insert-only history of decisions.
CREATE TABLE workflow_decisions (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  instance_id uuid NOT NULL,
  step_no     integer NOT NULL,
  decided_by  uuid NOT NULL,
  decision    text NOT NULL CHECK (decision IN ('approved', 'rejected')),
  comment     text CHECK (char_length(comment) <= 500),
  decided_at  timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, instance_id) REFERENCES workflow_instances (tenant_id, id),
  FOREIGN KEY (tenant_id, decided_by) REFERENCES users (tenant_id, id)
);
-- A person approves at most once per instance.
CREATE UNIQUE INDEX workflow_decisions_one_approval ON workflow_decisions (tenant_id, instance_id, decided_by) WHERE decision = 'approved';

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['workflow_definitions', 'workflow_steps', 'workflow_instances', 'workflow_decisions'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
-- Versions, steps and decisions are never rewritten: only a definition's or instance's status moves.
GRANT SELECT, INSERT ON workflow_definitions, workflow_steps, workflow_instances, workflow_decisions TO atlas_app;
GRANT UPDATE (status, retired_at) ON workflow_definitions TO atlas_app;
GRANT UPDATE (status, closed_at) ON workflow_instances TO atlas_app;

INSERT INTO permissions (code) VALUES ('workflow.read'), ('workflow.write') ON CONFLICT DO NOTHING;

-- Same seed as 0042 (every grant kept). workflow.read arrives through @read; workflow.write only through admin's '*'.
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
