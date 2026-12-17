-- Sen3 Plus keys sold through Paddle Billing. One row per subscription.
CREATE TABLE plus_keys (
  key TEXT PRIMARY KEY,
  subscription_id TEXT NOT NULL UNIQUE,
  customer_id TEXT NOT NULL,
  -- The subscription's first transaction: the thanks page looks the key up by it.
  transaction_id TEXT NOT NULL UNIQUE,
  price_id TEXT,
  plan TEXT,
  status TEXT NOT NULL CHECK (status IN ('active', 'expired')),
  expires_at TEXT,
  instance_id TEXT,
  last_event_at TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

-- Webhook event ids already applied, so a redelivery changes nothing.
CREATE TABLE paddle_events (
  event_id TEXT PRIMARY KEY
);
