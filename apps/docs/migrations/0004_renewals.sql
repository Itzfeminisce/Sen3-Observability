-- When the renewal payment that is still unpaid first failed.
ALTER TABLE plus_keys ADD COLUMN past_due_since TEXT;
-- 1 when the subscription ends with the paid period instead of renewing.
ALTER TABLE plus_keys ADD COLUMN cancels INTEGER NOT NULL DEFAULT 0;
