-- Configurable approval workflow (ADR 0017). No rows means the default policy: one step, anyone with
-- purchase_order.approve except the creator.
CREATE TABLE approval_policies (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  entity     text NOT NULL CHECK (entity IN ('purchase_order')),
  -- Thresholds are in this currency; an order in another one fails closed (every step applies).
  currency   text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  updated_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, entity)
);
CREATE TABLE approval_policy_steps (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  policy_id  uuid NOT NULL,
  step_no    integer NOT NULL CHECK (step_no BETWEEN 1 AND 10),
  min_amount numeric(18, 2) NOT NULL CHECK (min_amount >= 0),
  -- NULL: any holder of purchase_order.approve.
  role_id    uuid,
  UNIQUE (tenant_id, policy_id, step_no),
  FOREIGN KEY (tenant_id, policy_id) REFERENCES approval_policies (tenant_id, id) ON DELETE CASCADE,
  FOREIGN KEY (tenant_id, role_id) REFERENCES roles (tenant_id, id)
);
CREATE TABLE purchase_order_approvals (
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id         uuid NOT NULL REFERENCES tenants (id),
  purchase_order_id uuid NOT NULL,
  step_no           integer NOT NULL,
  decided_by        uuid NOT NULL,
  decided_at        timestamptz NOT NULL DEFAULT now(),
  -- Two approvers cannot both satisfy a step, and one person decides at most one step of an order.
  UNIQUE (tenant_id, purchase_order_id, step_no),
  UNIQUE (tenant_id, purchase_order_id, decided_by),
  FOREIGN KEY (tenant_id, purchase_order_id) REFERENCES purchase_orders (tenant_id, id) ON DELETE CASCADE,
  FOREIGN KEY (tenant_id, decided_by) REFERENCES users (tenant_id, id)
);
DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['approval_policies', 'approval_policy_steps', 'purchase_order_approvals'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE, DELETE ON approval_policies, approval_policy_steps TO atlas_app;
-- Decisions are cleared when a draft is edited (the edit voids what was approved), never rewritten.
GRANT SELECT, INSERT, DELETE ON purchase_order_approvals TO atlas_app;

INSERT INTO permissions (code) VALUES ('approval_policy.write') ON CONFLICT DO NOTHING;
-- The administrator role holds every permission, so existing tenants get it from re-seeding.
SELECT atlas_seed_standard_roles(id) FROM tenants;
