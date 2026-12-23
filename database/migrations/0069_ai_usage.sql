-- AI usage and cost (ADR 0040 addendum). Tokens are recorded per model call in the audit log (action 'ai.usage'); no new table.
-- Providers do not report prices, so an admin may enter them (per million tokens, in whatever currency they pay in) and the
-- usage page shows an estimate. Both are optional; without them only tokens are shown.
ALTER TABLE ai_settings
  ADD COLUMN price_input_per_m numeric(12, 4) CHECK (price_input_per_m IS NULL OR price_input_per_m >= 0),
  ADD COLUMN price_output_per_m numeric(12, 4) CHECK (price_output_per_m IS NULL OR price_output_per_m >= 0);
