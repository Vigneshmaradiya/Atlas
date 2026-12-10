-- AI limits (ADR 0030): per-request output token budget and a per-user hourly request limit.
ALTER TABLE ai_settings
  ADD COLUMN max_tokens integer NOT NULL DEFAULT 1024 CHECK (max_tokens BETWEEN 64 AND 8192),
  ADD COLUMN user_hourly_limit integer NOT NULL DEFAULT 30 CHECK (user_hourly_limit BETWEEN 1 AND 10000);
