-- #1539 — the holding's note and its alarm are gone: their table goes, its index with it. No
-- foreign key points at it.
-- IRREVERSIBLE: the notes are not kept, except in the copy made before migrating (UPD-032).
DROP TABLE IF EXISTS holding_notes;
