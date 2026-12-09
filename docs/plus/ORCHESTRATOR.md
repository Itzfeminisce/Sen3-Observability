# Sen3 Plus: orchestrator

Scope (X approved 2026-12-09): Creem license keys, 30-day in-app trial (no card), $12/mo, $60/6mo, $108/yr, same features. Key via `SEN3_LICENSE_KEY` or Settings > License. Daily re-check, 7-day grace. Lapse: Plus features off, free keeps working, no data deleted. Manage billing opens the Creem portal. Public site sen3.penv.cloud (Cloudflare Pages) with install.sh; public ghcr image.
Plus features (9; GitLab is not built, so not gated): team, roles, sso, alerts (Slack/webhook; email free), metric_monitors, github, retention (>30 days), quotas, monitors (>1 cron+uptime).
Creem's license API needs the store's secret key, so servers call a Pages Function on sen3.penv.cloud that holds it (pending X's pick, recommended).
Never: edit an applied migration (add new ones only); print or commit keys; credit "fork of Rustrak" on the site; vendor names, env vars or error codes in the UI.
Models: opus (medium) for license core, proxy and final gate; sonnet for UI, gates, site; haiku for copy/i18n.
Design: docs/plus/frames (index INDEX.md), canvas https://claude.ai/artifact/UkU1Ro3pQrvBs4bAoquqmM.
Branch: claude/project-thread-6nbepr, one PR per phase, merged when green.
