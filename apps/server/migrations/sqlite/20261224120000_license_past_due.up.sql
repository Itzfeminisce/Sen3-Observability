-- The license service's last word on payment: a renewal failed and is being
-- retried. Plus stays on; the License page says so.
ALTER TABLE license ADD COLUMN past_due BOOLEAN NOT NULL DEFAULT FALSE;
