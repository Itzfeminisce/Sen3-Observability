-- What the license service last said of an active key's next payment: it
-- failed, it will not come because the subscription ends, or the card it
-- would use expires before it.
ALTER TABLE license ADD COLUMN past_due BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE license ADD COLUMN cancels BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE license ADD COLUMN card_expiring BOOLEAN NOT NULL DEFAULT FALSE;
