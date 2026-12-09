-- This install's Sen3 Plus license: one row, written by the server only.
-- `key` is the license key as entered or set in SEN3_LICENSE_KEY; the API
-- never returns it, only a hint.
CREATE TABLE license (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    key TEXT,
    -- none | server (SEN3_LICENSE_KEY) | app (entered in Settings)
    source TEXT NOT NULL DEFAULT 'none',
    instance_id TEXT,
    -- The proxy's last answer: active | inactive | expired | disabled.
    status TEXT,
    -- monthly | six_monthly | yearly
    plan TEXT,
    expires_at TEXT,
    trial_started_at TEXT,
    last_checked_at TEXT,
    last_ok_at TEXT,
    grace_started_at TEXT
);

INSERT INTO license (id) VALUES (1);
