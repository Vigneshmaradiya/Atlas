-- Needed for gen_random_uuid() on older Postgres; harmless on 13+.
CREATE EXTENSION IF NOT EXISTS pgcrypto;
