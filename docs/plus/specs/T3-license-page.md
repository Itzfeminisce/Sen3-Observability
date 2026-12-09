# T3 License page (dashboard + client; needs T1)
- @rustrak/client (packages/client): add license methods per CONTRACT.md. Dashboard hooks in features/license/api (pattern: features/uptime/api/queries.ts, mutations.ts; api from shared/api/rustrak.ts).
- Page: Settings > License, nav placed between Storage and Instance (routes/_authenticated/settings/storage.tsx, instance.tsx). Frames: Main, LicenseTrial, LicenseTrialEnded, LicenseActive, LicenseGrace, LicenseExpired, LicenseEnterKey, LicenseInvalidKey, LicenseKeyInUse, LicenseChoosePlan, LicenseServerKey, LicenseTrialStarted, LicenseActivated, LicenseOffline, LicenseRemoveKey.
- Plan links open https://sen3.penv.cloud/pricing?plan=<monthly|six_monthly|yearly>. Manage billing calls POST /api/license/portal and opens the url.
- Reuse existing UI components (SettingSection etc.). Strings in all 7 locales.
