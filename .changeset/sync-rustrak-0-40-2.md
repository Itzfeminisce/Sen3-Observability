---
"@rustrak/server": minor
"docs": patch
---

Brings in Rustrak 0.39.0 to 0.40.2 and its unreleased data scrubbing: Session Replay, stack trace grouping, archive conditions, new alert triggers, plugin integrations, data scrubbing rules, and security fixes for uptime checks, cron check-ins and SSO linking. Session Replay needs Sen3 Plus and is part of the trial. Slack, webhook and GitHub sends made by plugins need Sen3 Plus too, like alert rules, and the 30-day limit on Free covers replays and debug files. OTLP traces go through each project's data scrubbing.
