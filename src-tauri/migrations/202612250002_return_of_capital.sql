-- ROC-010 — a return of capital's total received and the currency it was entered in: the
-- asset's or the account's. Empty on every other transaction.
ALTER TABLE transactions ADD COLUMN received_amount INTEGER;
ALTER TABLE transactions ADD COLUMN received_currency TEXT;
