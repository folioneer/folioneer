-- FRA entity / FRA-024 (#525) — the operation a line was recorded with: the lines of one
-- operation recorded together share it (a split, free shares or a share exchange and its
-- Fraction); NULL on a line recorded alone. Loose metadata: no foreign key, nothing refused
-- by it; removing a group follows it (FRA-041). `Fraction` is a value of the unchecked
-- `transaction_type` column.
ALTER TABLE transactions ADD COLUMN operation_group_id TEXT;
CREATE INDEX IF NOT EXISTS idx_transactions_operation_group_id ON transactions (operation_group_id)
    WHERE operation_group_id IS NOT NULL;
