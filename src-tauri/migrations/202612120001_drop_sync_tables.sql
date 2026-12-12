-- #1080 — multi-device sync is gone: its own tables go, each with its indexes and whatever it
-- held (a membership, changes noted or waiting, notices). No foreign key points at them.
-- The rank columns `sync_logical_timestamp`, `sync_origin` and `sync_device_id` stay, unread,
-- on the portfolio's tables: dropping a column rewrites its table, and none is rewritten here.
-- IRREVERSIBLE: what these tables held is not kept, except in the copy made before migrating
-- (UPD-032). The files of a shared folder are left where they are.
DROP TABLE IF EXISTS conflict_notices;
DROP TABLE IF EXISTS held_back_changes;
DROP TABLE IF EXISTS sync_received_states;
DROP TABLE IF EXISTS sync_cursors;
DROP TABLE IF EXISTS tombstones;
DROP TABLE IF EXISTS changes;
DROP TABLE IF EXISTS sync_device;
