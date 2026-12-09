# Contract (types only)

LicenseState = free | trial | trial_ended | active | grace | expired
Source = none | server (SEN3_LICENSE_KEY) | app (entered in Settings)
GET /api/license -> { state, source, plan: monthly|six_monthly|yearly|null, key_hint: "S3P-••••-7F2A"|null,
  trial_ends_at, renews_at, grace_ends_at, last_checked_at, offline: bool, features: { <code>: bool } }
POST /api/license/trial -> same (starts 30-day trial once per install; 409 if already used)
POST /api/license/key { key } -> same | 422 { error: invalid_key | key_in_use }
DELETE /api/license/key -> same (deactivates instance via proxy, best effort)
POST /api/license/portal -> { url }
Feature codes: team roles sso alerts metric_monitors github retention quotas monitors
Gate error: HTTP 402 { error: "plus_required", feature: <code> }
Proxy (SEN3_LICENSE_URL, default https://sen3.penv.cloud/api/license):
  POST /activate {key, instance_name} | /validate {key, instance_id} | /deactivate {key, instance_id} | /portal {key, instance_id}
  -> { status: active|inactive|expired|disabled, instance_id, expires_at, plan, url? } | 4xx { error: invalid_key|key_in_use|limit }
Grace: 7 days. Offline (proxy unreachable): keep last state for 7 days from last_ok_at, then expired. Re-check daily.
