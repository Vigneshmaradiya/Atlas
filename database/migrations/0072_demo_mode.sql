-- Demo mode (ADR 0042). Nothing here changes behaviour until ATLAS_DEMO=1: no column below is set otherwise.
--  * tenants.expires_at: an organisation made through sign-up in demo mode is dropped whole by the worker after this time.
--  * tenants.max_users: an optional ceiling on the organisation's users (set for demo organisations; NULL = no limit).
--  * users.expires_at: a throw-away "Try with demo data" user stops being able to sign in after this time. The row stays
--    (audit entries refer to it and are append-only); the nightly demo reset drops the whole shared organisation.
-- atlas:contract-ok the indexes are partial and cover columns that are NULL on every existing row, so they build instantly.
ALTER TABLE tenants
  ADD COLUMN expires_at timestamptz,
  ADD COLUMN max_users integer CHECK (max_users > 0);
ALTER TABLE users ADD COLUMN expires_at timestamptz;
CREATE INDEX tenants_expires_at ON tenants (expires_at) WHERE expires_at IS NOT NULL;
CREATE INDEX users_expires_at ON users (expires_at) WHERE expires_at IS NOT NULL;

-- Whoever inserts a user (invitation, join request, administrator) meets the ceiling, so no code path can forget it.
-- SQLSTATE 53400 (configuration_limit_exceeded) is shown to the person as a conflict with this message.
-- The check runs when the transaction COMMITS (a deferred constraint trigger), under a per-organisation lock: two transactions that
-- each add a user at the same moment cannot both count room for one more, because the second one counts only after the first has
-- committed and so sees its row.
CREATE FUNCTION users_org_cap() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE cap integer;
BEGIN
  SELECT max_users INTO cap FROM tenants WHERE id = NEW.tenant_id;
  IF cap IS NULL THEN
    RETURN NULL;
  END IF;
  PERFORM pg_advisory_xact_lock(hashtext('atlas.users.cap'), hashtext(NEW.tenant_id::text));
  IF (SELECT count(*) FROM users WHERE tenant_id = NEW.tenant_id) > cap THEN
    RAISE EXCEPTION 'this demo organisation is limited to % users' , cap USING ERRCODE = '53400';
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER users_org_cap AFTER INSERT ON users DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION users_org_cap();

-- "Try with demo data" is rate limited per client address like sign-up is.
ALTER TABLE login_attempts DROP CONSTRAINT login_attempts_kind_check;
ALTER TABLE login_attempts ADD CONSTRAINT login_attempts_kind_check CHECK (kind IN ('login', 'forgot', 'signup', 'demo'));

-- An organisation can now be dropped whole while others live on (ADR 0042). A partner message belongs to both organisations
-- it names, so the survivor keeps its copy: the foreign keys to `tenants` go (RLS still limits who reads a message). A message whose
-- two organisations are both gone is deleted by the drop. partner_links.counterparty_tenant_id keeps its key: a drop sets it to NULL.
ALTER TABLE partner_messages DROP CONSTRAINT IF EXISTS partner_messages_sender_tenant_id_fkey;
ALTER TABLE partner_messages DROP CONSTRAINT IF EXISTS partner_messages_recipient_tenant_id_fkey;
