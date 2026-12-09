export const PRICING_URL = 'https://sen3.pages.dev/pricing';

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
] as const;

export type PlusFeature = (typeof PLUS_FEATURES)[number];
