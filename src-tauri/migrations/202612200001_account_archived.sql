-- ACC-060 — whether an emptied account is put aside: its history kept, nothing written in it.
ALTER TABLE accounts ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1));
