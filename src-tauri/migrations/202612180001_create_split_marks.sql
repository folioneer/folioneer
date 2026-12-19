-- MKT-235 — a split mark: the owner's mark on a reported split (MKT-230), saying it is handled
-- in one account. MKT-238 — it names the account, the asset and the split's date, whatever
-- factor a reading reports for that date. Both FKs cascade: deleting the account (ACC-006A)
-- or the asset deletes its split marks.
CREATE TABLE IF NOT EXISTS split_marks (
    account_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    date TEXT NOT NULL,
    PRIMARY KEY (account_id, asset_id, date),
    FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE,
    FOREIGN KEY (asset_id) REFERENCES assets(id) ON DELETE CASCADE
);

-- The asset_id FK has no leftmost-column covering index (the PK starts with account_id),
-- so an explicit index keeps ON DELETE CASCADE checks off a full scan.
CREATE INDEX IF NOT EXISTS idx_split_marks_asset_id ON split_marks (asset_id);
