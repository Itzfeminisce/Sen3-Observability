# T4 locked UI (dashboard; needs T3)
- One shared component: lime "Plus" chip by the control; control looks disabled; click opens popover (name, one-line benefit, Start free trial, See plans). Lists use the inline hint row. Also handle 402 plus_required from any mutation by opening the same popover.
- TrialBanner frame: slim app-wide bar when trial ends in <= 7 days or in grace. Sidebar "Plus · 3d" chip.
- Apply to: LockedTeam (settings/team invite-form), LockedRoles (settings/roles), LockedSSO (login link-account / team), LockedAlerts (alert integration-config-dialog Slack/webhook), LockedMetricMonitor (features/metric), LockedIntegrations (settings/integrations/github; no GitLab), LockedRetention (storage retention dialogs: options > 30 days), LockedQuotas (projects/$id/settings/data.tsx), LockedMonitors (monitor-form, uptime-form when one exists).
- Read only the Locked* frame for the place you edit. Strings in all 7 locales.
