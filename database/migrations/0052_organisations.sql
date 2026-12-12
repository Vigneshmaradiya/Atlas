-- Organisations (ADR 0047): a URL slug per tenant, custom domains proven by DNS, join policy and requests, sign-up throttling.
-- Resolving a host to an organisation before sign-in, and creating a tenant, use the owner connection on purpose (as sign-in
-- does, ADR 0046); everything tenant-scoped after that runs under begin_tenant and RLS.

-- Names no organisation may take as a subdomain. The same list lives in atlas_identity::org::RESERVED; a test keeps them equal.
CREATE FUNCTION atlas_slug_reserved(s text) RETURNS boolean LANGUAGE sql IMMUTABLE AS $$
  SELECT s = ANY (ARRAY['www', 'app', 'api', 'admin', 'administrator', 'id', 'login', 'logout', 'signin', 'signup', 'register',
    'static', 'assets', 'cdn', 'files', 'mail', 'email', 'smtp', 'imap', 'ftp', 'ns1', 'ns2', 'root', 'support', 'help', 'status',
    'docs', 'blog', 'billing', 'dev', 'staging', 'test', 'demo', 'atlas', 'auth', 'sso', 'keycloak', 'web', 'localhost',
    'internal', 'system', 'public', 'private', 'secure', 'account', 'accounts', 'dashboard', 'console'])
$$;

ALTER TABLE tenants
  ADD COLUMN slug text,
  ADD COLUMN join_policy text NOT NULL DEFAULT 'none' CHECK (join_policy IN ('none', 'request', 'auto')),
  ADD COLUMN join_role_id uuid,
  ADD COLUMN allowed_email_domains text[] NOT NULL DEFAULT '{}',
  ADD CONSTRAINT tenants_slug_format CHECK (slug ~ '^[a-z0-9][a-z0-9-]{1,38}[a-z0-9]$' AND NOT atlas_slug_reserved(slug)),
  ADD CONSTRAINT tenants_join_role_fk FOREIGN KEY (id, join_role_id) REFERENCES roles (tenant_id, id),
  ADD CONSTRAINT tenants_join_needs_role CHECK (join_policy = 'none' OR join_role_id IS NOT NULL);
CREATE UNIQUE INDEX tenants_slug_unique ON tenants (slug);

-- Existing organisations get a slug from their name; clashes and unusable names get a short id suffix.
WITH named AS (
  SELECT id, created_at, trim(BOTH '-' FROM left(regexp_replace(lower(name), '[^a-z0-9]+', '-', 'g'), 40)) AS b FROM tenants
), usable AS (
  SELECT id, created_at,
         CASE WHEN length(b) BETWEEN 3 AND 40 AND NOT atlas_slug_reserved(b) THEN b ELSE 'org-' || left(replace(id::text, '-', ''), 8) END AS s
  FROM named
), ranked AS (
  SELECT id, s, row_number() OVER (PARTITION BY s ORDER BY created_at, id) AS n FROM usable
)
UPDATE tenants t SET slug = CASE WHEN r.n = 1 THEN r.s ELSE left(r.s, 31) || '-' || left(replace(t.id::text, '-', ''), 8) END
FROM ranked r WHERE r.id = t.id;

-- The app role may change its own organisation's settings (RLS confines it to its own row). Never the id or the creation time.
GRANT UPDATE (name, slug, join_policy, join_role_id, allowed_email_domains) ON tenants TO atlas_app;

-- Email ownership is not proven yet (no mailer, ADR 0047): always null for now.
ALTER TABLE users ADD COLUMN email_verified_at timestamptz;

-- Custom domains. Anyone may claim a name; only one organisation may have it verified, and only verified names resolve.
CREATE TABLE tenant_domains (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  domain       text NOT NULL CHECK (domain = lower(domain) AND length(domain) BETWEEN 4 AND 253),
  verify_token text NOT NULL CHECK (length(verify_token) >= 32),
  verified_at  timestamptz,
  created_at   timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, domain)
);
CREATE UNIQUE INDEX tenant_domains_verified_unique ON tenant_domains (domain) WHERE verified_at IS NOT NULL;
ALTER TABLE tenant_domains ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tenant_domains
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE, DELETE ON tenant_domains TO atlas_app;

-- People asking to join an organisation by its email domain. No user exists until an administrator approves; the password is
-- stored only as an argon2 hash and is moved to the credential on approval.
CREATE TABLE join_requests (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id     uuid NOT NULL REFERENCES tenants (id),
  email         text NOT NULL CHECK (email = lower(email) AND length(email) <= 254),
  display_name  text NOT NULL CHECK (btrim(display_name) <> '' AND length(display_name) <= 100),
  password_hash text NOT NULL CHECK (password_hash LIKE '$argon2id$%'),
  status        text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected')),
  created_at    timestamptz NOT NULL DEFAULT now(),
  decided_by    uuid,
  decided_at    timestamptz,
  UNIQUE (tenant_id, id),
  FOREIGN KEY (tenant_id, decided_by) REFERENCES users (tenant_id, id)
);
CREATE UNIQUE INDEX join_requests_one_open ON join_requests (tenant_id, email) WHERE status = 'pending';
ALTER TABLE join_requests ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON join_requests
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE ON join_requests TO atlas_app;

-- Sign-ups are throttled per client address in the same table as sign-in attempts (owner path only).
ALTER TABLE login_attempts DROP CONSTRAINT login_attempts_kind_check;
ALTER TABLE login_attempts ADD CONSTRAINT login_attempts_kind_check CHECK (kind IN ('login', 'forgot', 'signup'));

INSERT INTO permissions (code) VALUES ('organisation.manage') ON CONFLICT DO NOTHING;
-- The admin role is '*', so re-running the seed gives every administrator the new code.
SELECT atlas_seed_standard_roles(id) FROM tenants;
