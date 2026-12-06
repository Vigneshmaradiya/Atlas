-- Custom fields (ADR 0014, step 1), on suppliers and products first. An organisation describes extra fields as data;
-- values live in an `extensions` object on the row and are validated in Rust against these definitions.
CREATE TABLE custom_field_definitions (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  entity     text NOT NULL CHECK (entity IN ('supplier', 'product')),
  key        text NOT NULL CHECK (key ~ '^[a-z][a-z0-9_]{0,39}$'),
  label      text NOT NULL CHECK (btrim(label) <> '' AND length(label) <= 80),
  kind       text NOT NULL CHECK (kind IN ('text', 'decimal', 'date', 'boolean', 'select')),
  required   boolean NOT NULL DEFAULT false,
  -- select: the allowed values. text: ignored. Others: empty.
  options    jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(options) = 'array'),
  max_length integer CHECK (max_length BETWEEN 1 AND 1000),
  scale      integer CHECK (scale BETWEEN 0 AND 6),
  position   integer NOT NULL DEFAULT 0,
  -- A definition that holds data is deactivated, never deleted.
  active     boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, entity, key)
);
ALTER TABLE custom_field_definitions ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON custom_field_definitions
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE ON custom_field_definitions TO atlas_app;

ALTER TABLE suppliers ADD COLUMN extensions jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(extensions) = 'object');
ALTER TABLE products  ADD COLUMN extensions jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(extensions) = 'object');

INSERT INTO permissions (code) VALUES ('custom_field.write') ON CONFLICT DO NOTHING;
-- The administrator role holds every permission, so existing tenants get it from re-seeding.
SELECT atlas_seed_standard_roles(id) FROM tenants;
