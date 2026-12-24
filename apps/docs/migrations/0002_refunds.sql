-- Refunds and chargebacks: a key is revoked while an approved one covers its
-- latest payment, so what is stored is the payment and the adjustments.

-- NULL on rows from before this migration: their first transaction.
ALTER TABLE plus_keys ADD COLUMN latest_transaction_id TEXT;
ALTER TABLE plus_keys ADD COLUMN latest_period_start TEXT;
ALTER TABLE plus_keys ADD COLUMN latest_items INTEGER;

-- Newest known state of each Paddle adjustment, kept even without a Plus row:
-- it can arrive before the transaction that mints the key.
CREATE TABLE paddle_adjustments (
  adjustment_id TEXT PRIMARY KEY,
  transaction_id TEXT NOT NULL,
  action TEXT NOT NULL,
  status TEXT NOT NULL,
  -- Line items adjusted in full; NULL is the whole transaction.
  full_items INTEGER,
  occurred_at TEXT NOT NULL
);
CREATE INDEX paddle_adjustments_transaction ON paddle_adjustments (transaction_id);
