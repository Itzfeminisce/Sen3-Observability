-- Links mailed to move a Plus key off a lost server. A token is kept as its
-- SHA-256 only; `instance_id` is the install that held the key when it was sent.
CREATE TABLE plus_moves (
  token_hash TEXT PRIMARY KEY,
  key TEXT NOT NULL,
  instance_id TEXT NOT NULL,
  created_at TEXT NOT NULL,
  expires_at TEXT NOT NULL,
  used_at TEXT
);

CREATE INDEX plus_moves_key ON plus_moves (key, created_at);
