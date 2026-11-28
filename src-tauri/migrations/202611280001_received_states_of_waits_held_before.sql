-- #928 / CFR-011 — a change this device held back before it noted the states it received
-- (202611220001, #925), waiting for a state of its own record, is released once: that state is
-- noted as received, and the next sync decides the change against the
-- state this device holds. Only rows held back before that migration ran, and only a wait for
-- the change's own record: a wait for a parent names another record. Idempotent.
-- Accepted: a wait for a state received and ignored cannot be told from one for a state not
-- yet received, so both are decided at the first sync after the upgrade. The base was
-- published before the change that names it, so every sync since #925 read it; and a change
-- decided early prevails over its base when that arrives, as it would have once applied.
-- IRREVERSIBLE: the states noted here are not told apart from those a sync noted; they are
-- local, and go when the device leaves sync (SYN-082).
INSERT OR IGNORE INTO sync_received_states (record_kind, record_identity, logical_timestamp)
SELECT waiting_kind, waiting_identity, json_extract(payload, '$.based_on')
FROM held_back_changes
WHERE json_extract(payload, '$.based_on') IS NOT NULL
  AND waiting_kind = json_extract(payload, '$.record_kind')
  AND waiting_identity = json_extract(payload, '$.record_identity')
  AND datetime(held_since) < (
      SELECT installed_on FROM _sqlx_migrations WHERE version = 202611220001
  );
