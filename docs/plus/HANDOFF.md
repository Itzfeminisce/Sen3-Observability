# Sen3 Plus: handoff

## Rules
- Never read a file whole: grep -n / rg -l, then sed -n exact ranges. Never open files over 300 lines in full, lockfiles or build output.
- Read only your spec in docs/plus/specs/ and the frames it names (grep docs/plus/frames/INDEX.md, open only those .dc.html).
- Read the LATEST official docs live for any API or crate you use (Creem, Cloudflare Pages, sqlx, actix). Never from memory. Name the pages in your report.
- New migrations only, in both apps/server/migrations/sqlite and /postgres, named after the latest one. Never edit an existing migration.
- Never print, log or commit a key. Tests use obviously fake keys (S3P-TEST-0000).
- UI copy matches frames verbatim. No vendor names, env vars or error codes in the UI. Every string in all 7 locales (apps/dashboard/src/shared/i18n/messages).
- Pure logic (license state, gate decisions) is pure functions with unit tests; I/O at the edges.
- Checks: only for what you touched, output piped through tail/grep. Server: `cd apps/server && cargo fmt && cargo clippy --all-targets -- -D warnings 2>&1 | tail -5 && cargo test <filter> 2>&1 | tail -5`. Dashboard: `pnpm --filter @rustrak/dashboard exec tsc --noEmit | head -20` and `biome check <files>`.
- Commit messages: `type: description`, no attribution lines. Tick your task and add one log line.
- Report in 2-4 lines.

## Conventions (T1 fills, 6 lines max)
- Server gate: `.wrap(crate::services::license::gate(Feature::X))` on a scope/resource answers 402 `{error:"plus_required",feature}`; in a handler use `web::Data<License>` and `license.require(Feature::X)` (Err is a `ResponseError`).
- Feature codes: `services::license::Feature::{Team,Roles,Sso,Alerts,MetricMonitors,Github,Retention,Quotas,Monitors}`; `.code()` is the wire string.
- Pure rules in `services/license/state.rs` (`evaluate`, `apply`, `plus_enabled`); the in-memory row is the source for gates, no DB read per request.
- API: `routes/license.rs`, schemas `LicenseView`, `LicenseKeyRefused`, `LicensePortal`, `PlusRequired` in openapi.json (`license.get/startTrial/setKey/removeKey/portal`).
- Tests: `tests/integration/license_test.rs` has a fake proxy and a gate test to copy; fake keys `S3P-TEST-0000` (active), `S3P-TEST-1111` (in use).

## Tasks
- [x] T1 opus: server license core (specs/T1-license-core.md)
- [x] T2 sonnet: server gates for the 9 features (specs/T2-gates.md)
- [x] T3 sonnet: client + Settings > License page, 15 License* frames (specs/T3-license-page.md)
- [x] T4 sonnet: Plus chip, popover, trial bar, sidebar chip, Locked* frames (specs/T4-locked-ui.md)
- [x] T5 opus: Pages Function license proxy (specs/T5-proxy.md)
- [x] T6 sonnet: public site pages + install.sh (specs/T6-site.md)
- [x] T7 sonnet: public ghcr image workflow + Pages deploy (specs/T7-ship.md)

## Log
- T1: license table (20261219000000), services/license (state, proxy, gate), /api/license routes, daily license_check job, openapi regenerated.
- T6: public site (landing, /pricing, /install, /thanks) in apps/docs on layouts/plus-site.astro + styles/plus-site.css; Creem URL placeholders in src/plus-links.ts; public/install.sh (shellcheck clean).
- T1 fix: only invalid_key/key_in_use/limit 4xx reject (else Unreachable); re-entered held key validates; grace starts at min(expiry, now); env key change deactivates the old seat in load; LicenseRow Debug shows key_hint only.
- T5: apps/docs/functions/api/license/[action].ts over pure functions/_license/proxy.ts (node:test); Creem 404/400 invalid_key, activate 403 key_in_use, outages 502; portal walks the product's subscribers (Creem has no license-to-customer lookup, 45-subrequest cap); no per-IP limit (Pages has no rate limiting binding).
- T6 fix: install.sh single-quotes .env values, rejects ' and newline, idempotent re-run, http://localhost site, stty trap, Caddy gets only DOMAIN; --mt AA; removed unused landing components (features, hero, sdks, dsn-diff, feature, product, deploy, flow, showcase, scaled, code, controls, static-bars, deploy-shot).
- T2: 402 gates on the 9 features (routes/plus.rs `refuse`, also reached by MCP); free tier runs only the oldest monitor (services/monitor_quota.rs, computed per tick, no migration); alerts, quotas and metric evaluation check the license at delivery; tests/common `state` starts a trial, `free_state` does not.
- T5 fix: Creem 403 is 502 (bad API key); 400/404 refuse a key only with Creem's error shape, activation limit in the 400 message is key_in_use; portal requires the sent live instance (else 400 invalid_key, no walk); failed walk/lookup/billing answers with creem.io/portal/login (verified in docs.creem.io customer-portal).
- T3: client regenerated (license.get/startTrial/setKey/removeKey/portal); Settings > License (features/license, routes/settings/license.tsx, nav between Storage and Instance); strings in 7 locales under `license`; KeyInUse frame's Manage billing links to the pricing page (portal needs a held key).
- T7: publish-image.yml (ghcr.io/itzfeminisce/sen3, amd64+arm64 native runners, latest/tag/sha) and deploy-site.yml (wrangler pages deploy dist from apps/docs, project sen3, skips without secrets); deploy-docs.yml is manual-only.
- T2 fix: retention refuses only values raised above 30/forever over the stored ones; free runner skips disabled uptime monitors (cron monitors have no disabled state); lapsed installs can rename/disable Slack and webhook channels (new credentials or enabling still 402); count-then-insert race left (services take a pool, not a transaction).
- T3 fix: key_in_use shows Manage billing (portal, or Creem login with no key); page owner-only (usePermissions().isOwner); errorComponent with retry; 422 {error} read through RustrakClient is tested; Dialog/Field focus and ids come from Base UI, unchanged.
- T4: shared/ui/components/plus.tsx (PlusChip, PlusHint, PlusPanel; context filled by routes/_authenticated/-components/plus-frame.tsx with TrialBanner, sidebar chip and a 402 dialog via shared/api/plus-required.ts); applied to team, roles, sso (create-account), integrations catalogue (github, non-email alerts), metric monitor buttons, retention selects, quotas, monitor form; no SSO setup screen exists so LockedSSO is only the create-account chip; copy for sso/quotas/monitors popovers invented where frames had none.
- CI fix: docs biome format; readiness test builds the app before closing the pool (license loads at startup); e2e setup starts a trial after login.
- T4 fix: 402 no longer toasts beside the Plus dialog (isPlusRequired reads bare or wrapped errors, applyServerFieldErrors skips it); alerts/sso hints in provider forms and Settings > Instance; monitors counter, locked New monitor on cron/uptime lists, uptime form gated; banner dismissal in localStorage per kind and deadline; chip aria-label; strings in 7 locales.
- Final-gate fix: Cloudflare secrets only in the credentials-check step env; image inspect via env VERSION; lapsed SSO still signs in already-linked identities (start/config open when any exist) while provisioning, linking and create-ahead stay 402; per-event quota uses License::plus() (cached, refreshed on save and every 60s) only for projects with own limits.
