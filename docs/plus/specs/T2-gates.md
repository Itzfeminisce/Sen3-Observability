# T2 server gates (needs T1)
Call T1's require_plus at each create/update point; return 402 {error:"plus_required",feature}. Never delete data on lapse.
- team: routes/invitations.rs:78 create_invitation. Existing members stay.
- roles: routes/roles.rs:295 create_role (+ update). Existing assignments keep working.
- sso: OIDC login/link (routes/auth.rs:56, routes/team.rs:121,137) refused when unlicensed with a clear message; password login unaffected.
- alerts: routes/alerts.rs:203 create_channel (+ update) only when method is Slack or webhook (email free). Sending to Slack/webhook channels skipped while unlicensed (services/notification).
- metric_monitors: routes/metric_monitors.rs:95 create; evaluation skipped while unlicensed.
- github: routes/github.rs:157,226,439,737 (connect, repo link, create issue).
- retention: routes/storage.rs:336 update_retention rejects days > 30 (and "forever"); global and per-project. Enforcement unchanged (keeps data).
- quotas: routes/projects.rs:275-294 setting per-project rate limits; while unlicensed services/rate_limit.rs uses global defaults.
- monitors: routes/monitors.rs:130 + routes/uptime.rs:77: creating a monitor when cron+uptime total >= 1. While unlicensed, only the oldest monitor runs; others paused, not deleted.
Tests: one per gate (licensed passes, free gets 402). Reuse existing route test helpers.
