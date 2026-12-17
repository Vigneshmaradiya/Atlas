-- Realised exchange gain or loss (ADR 0062): the two accounts a settlement difference is posted to.
-- atlas:contract-ok adds only nullable columns with composite foreign keys.
ALTER TABLE finance_account_settings
  ADD COLUMN fx_gain_account_id uuid,
  ADD COLUMN fx_loss_account_id uuid,
  ADD FOREIGN KEY (tenant_id, company_id, fx_gain_account_id) REFERENCES accounts (tenant_id, company_id, id),
  ADD FOREIGN KEY (tenant_id, company_id, fx_loss_account_id) REFERENCES accounts (tenant_id, company_id, id);
GRANT UPDATE (fx_gain_account_id, fx_loss_account_id) ON finance_account_settings TO atlas_app;
