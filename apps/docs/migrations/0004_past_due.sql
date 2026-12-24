-- 1 while a renewal payment is failing and Paddle is retrying it. The key
-- stays active meanwhile; the License page shows a notice.
ALTER TABLE plus_keys ADD COLUMN past_due INTEGER NOT NULL DEFAULT 0;
