-- AI providers and an encrypted key (ADR 0040). Additive: existing settings keep working (the environment-variable key stays).
-- The key is sealed in the application with AES-256-GCM and the server secret ATLAS_SECRETS_KEY; the database only ever holds
-- the sealed text, and the API never returns it.
ALTER TABLE ai_settings DROP CONSTRAINT ai_settings_provider_check;
ALTER TABLE ai_settings ADD CONSTRAINT ai_settings_provider_check CHECK (provider IN
  ('anthropic', 'openai_compatible', 'local', 'openai', 'gemini', 'mistral', 'groq', 'openrouter', 'together'));
ALTER TABLE ai_settings
  ADD COLUMN api_key_cipher text CHECK (api_key_cipher ~ '^v1:[0-9a-f]+$' AND length(api_key_cipher) BETWEEN 59 AND 2000),
  -- A custom endpoint may want the key in a second header as well (for example api-key); never a standard header.
  ADD COLUMN extra_header_name text CHECK (extra_header_name ~ '^[A-Za-z0-9-]{1,64}$');
