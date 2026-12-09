# T1 license core (server)
Contract: CONTRACT.md. Touch: apps/server/src/{config.rs,app.rs,routes/,services/,scheduler/jobs.rs}, new migration pair, openapi if routes are documented there.
- Config: SEN3_LICENSE_KEY (optional), SEN3_LICENSE_URL (default https://sen3.penv.cloud/api/license). config.rs:11 Config, env helpers there.
- Migration (sqlite + postgres, new file after 20261218000000): single-row table `license` (key nullable, source, instance_id, status, plan, expires_at, trial_started_at, last_checked_at, last_ok_at, grace_started_at). Store the key encrypted or as-is? Store as-is in DB is acceptable (server-side secret), never log it; API returns only key_hint (first 3 + last 4).
- Pure fn `evaluate(row, now) -> LicenseView` covering all states incl. trial 30d, grace 7d, offline 7d; unit tests per state and day edges.
- Pure fn `plus_enabled(view) -> bool` (trial|active|grace) and `require_plus(state, feature) -> Result<(), PlusRequired>` mapped to 402 {error:"plus_required",feature}. Expose an extractor or AppState handle T2 can call in one line.
- HTTP client to proxy (reqwest already in deps? check Cargo.toml; reuse). Timeouts 10s. Instance name = instance id/hostname already used by the server (grep "instance").
- Env key wins over app key; source=server then, and POST/DELETE key return 409.
- Daily job in scheduler/jobs.rs (register at app.rs:248) calls validate; also validate once at startup if a key exists.
- Routes per contract, admin/superuser only for writes (grep how other settings routes check admin). GET for any signed-in user.
- Tests: pure evaluate tests + route tests with a fake proxy (no network).
