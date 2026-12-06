-- A refused request (e.g. permission denied) has no entity to point at.
ALTER TABLE audit_logs ALTER COLUMN entity_id DROP NOT NULL;
