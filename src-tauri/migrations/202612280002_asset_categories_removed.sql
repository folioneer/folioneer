-- no-transaction
-- #1538 — the asset categories are gone: the column of the assets that names one, its index,
-- then the table. The column is part of a foreign key, which SQLite drops only with its table:
-- `assets` is built again without it. Foreign keys are off meanwhile, so that no price, no
-- transaction nor anything else that names an asset is removed or refused with the old table;
-- SQLite changes that setting only outside a transaction, hence the one written here. Run
-- again after it, the script leaves the same tables.
-- IRREVERSIBLE: the categories are not kept, except in the copy made before migrating (UPD-032).
-- reviewer-sql FP: the two statements outside the transaction are that setting alone — see #1538.
PRAGMA foreign_keys = OFF;
BEGIN;
CREATE TABLE assets_without_category (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    reference TEXT NOT NULL,
    asset_class TEXT NOT NULL,
    currency TEXT NOT NULL,
    risk_level INTEGER NOT NULL,
    is_deleted INTEGER NOT NULL DEFAULT 0,
    is_archived INTEGER NOT NULL DEFAULT 0,
    exchange_code TEXT NULL DEFAULT NULL,
    isin TEXT NULL DEFAULT NULL,
    price_refresh_blocked INTEGER NOT NULL DEFAULT 0,
    interest_bearing INTEGER NOT NULL DEFAULT 0,
    sync_logical_timestamp TEXT,
    sync_origin TEXT,
    sync_device_id TEXT,
    kind TEXT NOT NULL DEFAULT 'Custom'
);
INSERT INTO assets_without_category
    (id, name, reference, asset_class, currency, risk_level, is_deleted, is_archived,
     exchange_code, isin, price_refresh_blocked, interest_bearing, sync_logical_timestamp,
     sync_origin, sync_device_id, kind)
SELECT id, name, reference, asset_class, currency, risk_level, is_deleted, is_archived,
       exchange_code, isin, price_refresh_blocked, interest_bearing, sync_logical_timestamp,
       sync_origin, sync_device_id, kind
FROM assets;
DROP TABLE assets;
ALTER TABLE assets_without_category RENAME TO assets;
DROP TABLE IF EXISTS categories;
COMMIT;
PRAGMA foreign_keys = ON;
