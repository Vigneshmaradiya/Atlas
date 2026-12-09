-- Two-step requisition approval above an amount threshold (ADR 0027).
-- One row per tenant at most: no row means the one-step rule of ADR 0021.
CREATE TABLE requisition_approval_policies (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  -- The estimated amount of a requisition is in this currency.
  currency   text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  -- A requisition whose estimate is at or above this needs two distinct approvers.
  min_amount numeric(18, 2) NOT NULL CHECK (min_amount > 0),
  updated_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id)
);

-- What the requester expects it to cost (in the policy currency); the order's real prices come at conversion.
ALTER TABLE purchase_requisitions
  ADD COLUMN estimated_amount numeric(18, 2) CHECK (estimated_amount >= 0),
  -- Fixed when it is submitted, so changing the policy never alters a requisition already waiting.
  ADD COLUMN approvals_required smallint NOT NULL DEFAULT 1 CHECK (approvals_required IN (1, 2));

CREATE TABLE purchase_requisition_approvals (
  id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id      uuid NOT NULL REFERENCES tenants (id),
  requisition_id uuid NOT NULL,
  step_no        smallint NOT NULL CHECK (step_no IN (1, 2)),
  approved_by    uuid NOT NULL,
  approved_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, requisition_id, step_no),
  -- The same person cannot give both approvals.
  UNIQUE (tenant_id, requisition_id, approved_by),
  FOREIGN KEY (tenant_id, requisition_id) REFERENCES purchase_requisitions (tenant_id, id),
  FOREIGN KEY (tenant_id, approved_by) REFERENCES users (tenant_id, id)
);

-- Same freeze as before, now including the estimate.
CREATE OR REPLACE FUNCTION pr_content_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.status <> 'draft' AND (NEW.company_id, NEW.warehouse_id, NEW.needed_by, NEW.reason, NEW.estimated_amount)
       IS DISTINCT FROM (OLD.company_id, OLD.warehouse_id, OLD.needed_by, OLD.reason, OLD.estimated_amount) THEN
    RAISE EXCEPTION 'a % purchase requisition cannot be edited', OLD.status;
  END IF;
  RETURN NEW;
END $$;

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['requisition_approval_policies', 'purchase_requisition_approvals'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE, DELETE ON requisition_approval_policies TO atlas_app;
-- Approvals are never rewritten or removed; a requisition that is rejected or cancelled keeps its history.
GRANT SELECT, INSERT ON purchase_requisition_approvals TO atlas_app;
