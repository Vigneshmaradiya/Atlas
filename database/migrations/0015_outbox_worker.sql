-- The outbox worker runs across tenants, so it is a separate role from atlas_app. It can read outbox
-- events of every tenant and record delivery state on them, and nothing else: no business tables,
-- no other columns of the outbox.
-- Roles are cluster-wide, so tolerate it already existing (including a concurrent creator, as in 0002).
DO $$ BEGIN
  CREATE ROLE atlas_worker NOLOGIN;
EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL;
END $$;
GRANT atlas_worker TO CURRENT_USER;

-- schema_version lets consumers cope with payload changes; attempts/last_error stop a poison event
-- from being retried forever (the worker skips events at its attempt limit).
ALTER TABLE outbox_events
  ADD COLUMN schema_version integer NOT NULL DEFAULT 1 CHECK (schema_version > 0),
  ADD COLUMN attempts       integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
  ADD COLUMN last_error     text;

GRANT SELECT ON outbox_events TO atlas_worker;
GRANT UPDATE (published_at, attempts, last_error) ON outbox_events TO atlas_worker;
CREATE POLICY worker_all ON outbox_events TO atlas_worker USING (true) WITH CHECK (true);

-- Published events are history: the worker may set published_at once but not undo it.
CREATE FUNCTION outbox_published_once() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.published_at IS NOT NULL THEN
    RAISE EXCEPTION 'outbox event % is already published', OLD.id;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER outbox_published_once BEFORE UPDATE ON outbox_events
  FOR EACH ROW EXECUTE FUNCTION outbox_published_once();
