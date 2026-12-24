-- #1408 / ACD-043C — a position a management fee emptied before the replay dated it (ACD-043A)
-- takes that fee's date as its closing date. Nothing held and the latest fee dated after what
-- the row says: that fee emptied it, since a later sale, write-off or transfer out would have
-- left its own date there. A position still held is left alone. Idempotent.
-- IRREVERSIBLE: the date replaced is not kept; the next replay of the position gives the same.
UPDATE holdings
SET last_sold_date = (
    SELECT MAX(t.date)
    FROM transactions t
    WHERE t.account_id = holdings.account_id
      AND t.asset_id = holdings.asset_id
      AND t.transaction_type = 'ManagementFee'
)
WHERE quantity = 0
  AND EXISTS (
      SELECT 1
      FROM transactions t
      WHERE t.account_id = holdings.account_id
        AND t.asset_id = holdings.asset_id
        AND t.transaction_type = 'ManagementFee'
        AND t.date > COALESCE(holdings.last_sold_date, '')
  );
