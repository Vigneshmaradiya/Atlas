-- Month-end revaluation of open foreign-currency receivables and payables (ADR 0062). One row per company and as-of date, so a
-- day is never revalued twice. atlas:contract-ok adds only a new table.
CREATE TABLE fx_revaluations (
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id         uuid NOT NULL REFERENCES tenants (id),
  company_id        uuid NOT NULL,
  as_of             date NOT NULL,
  entry_id          uuid NOT NULL,
  reversal_entry_id uuid NOT NULL,
  created_by        uuid NOT NULL,
  created_at        timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, as_of),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, entry_id) REFERENCES journal_entries (tenant_id, id),
  FOREIGN KEY (tenant_id, reversal_entry_id) REFERENCES journal_entries (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);
ALTER TABLE fx_revaluations ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON fx_revaluations
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON fx_revaluations TO atlas_app;
