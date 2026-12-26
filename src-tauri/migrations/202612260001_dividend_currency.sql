-- DIV-030 — the currency a dividend's amount was entered in: the asset's or the account's.
-- Empty on every other transaction.
ALTER TABLE transactions ADD COLUMN dividend_currency TEXT;

-- DIV-031 — a dividend recorded before is in the account's currency when its rate was one, in
-- the asset's otherwise.
-- IRREVERSIBLE: the currency is read from the rate once; the empty value before is not restored.
UPDATE transactions
SET dividend_currency = CASE
    WHEN exchange_rate = 1000000
        THEN (SELECT currency FROM accounts WHERE accounts.id = transactions.account_id)
    ELSE (SELECT currency FROM assets WHERE assets.id = transactions.asset_id)
END
WHERE transaction_type = 'Dividend' AND dividend_currency IS NULL;
