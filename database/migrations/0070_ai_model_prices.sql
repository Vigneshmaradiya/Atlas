-- AI usage dashboard (ADR 0040 addendum): a price per model, and a name for the connection so usage can be told apart when the
-- key or provider changes. Prices are what the admin enters (providers do not report them); cost is only ever an estimate.
-- The earlier single default price in ai_settings stays as the fallback for a model with no price of its own.
CREATE TABLE ai_model_prices (
  tenant_id          uuid NOT NULL REFERENCES tenants (id),
  model              text NOT NULL CHECK (btrim(model) <> '' AND length(model) <= 100),
  price_input_per_m  numeric(12, 4) NOT NULL CHECK (price_input_per_m >= 0),
  price_output_per_m numeric(12, 4) NOT NULL CHECK (price_output_per_m >= 0),
  updated_by         uuid,
  updated_at         timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, model),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);
ALTER TABLE ai_model_prices ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON ai_model_prices
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE, DELETE ON ai_model_prices TO atlas_app;

INSERT INTO ai_model_prices (tenant_id, model, price_input_per_m, price_output_per_m)
  SELECT tenant_id, model, price_input_per_m, price_output_per_m FROM ai_settings
  WHERE model IS NOT NULL AND price_input_per_m IS NOT NULL AND price_output_per_m IS NOT NULL
  ON CONFLICT DO NOTHING;

ALTER TABLE ai_settings ADD COLUMN connection_name text CHECK (connection_name IS NULL OR (btrim(connection_name) <> '' AND length(connection_name) <= 60));
