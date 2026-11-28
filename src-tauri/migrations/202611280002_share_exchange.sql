-- SHX entity (#957) — the exchange a transaction is a part of: its given side, its received
-- side and its cash part share it; the domain leaves it NULL on every other transaction. The
-- exchange kinds (`ShareExchangeGiven`, `ShareExchangeReceived`, `ShareExchangeCash`) are
-- values of the unchecked `transaction_type` column. `value_received`, on the received side
-- only, is the value of one share received on the exchange's date (SHX-011), or NULL.
ALTER TABLE transactions ADD COLUMN share_exchange_id TEXT;
ALTER TABLE transactions ADD COLUMN value_received INTEGER;
CREATE INDEX IF NOT EXISTS idx_transactions_share_exchange_id ON transactions (share_exchange_id)
    WHERE share_exchange_id IS NOT NULL;
