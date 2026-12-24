export const PRICING_URL = 'https://sen3.penv.cloud/pricing';
export const SUPPORT_EMAIL = 'accounts@penv.cloud';

/** The gates the server answers with `402 plus_required`, by wire code. */
export const PLUS_FEATURES = [
  'team',
  'roles',
  'sso',
  'alerts',
  'metric_monitors',
  'github',
  'retention',
  'quotas',
  'monitors',
  'replay',
] as const;

export type PlusFeature = (typeof PLUS_FEATURES)[number];

/** Cron and uptime monitors a Free install runs; more are saved but idle. */
export const FREE_MONITORS = 1;
