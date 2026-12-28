-- #1543 — the header no longer tells when this computer last fetched prices: the table that kept
-- that moment goes. It was the computer's, never the portfolio's (BAK-011).
-- IRREVERSIBLE: the moment is not kept, except in the copy made before migrating (UPD-032).
DROP TABLE IF EXISTS price_fetch_log;
