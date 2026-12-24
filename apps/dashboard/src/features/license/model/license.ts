import type { LicenseView } from '@rustrak/client';
import { PRICING_URL } from '@/shared/config/plus';

export type Plan = 'monthly' | 'six_monthly' | 'yearly';

const DAY_MS = 86_400_000;

/** Where a plan is bought. */
export function planUrl(plan: Plan): string {
  return `${PRICING_URL}?plan=${plan}`;
}

/** Whole days from `now` to `at`, never below zero; a missing date is zero. */
export function daysUntil(at: string | null | undefined, now: Date): number {
  if (!at) return 0;
  const left = new Date(at).getTime() - now.getTime();
  return Number.isNaN(left) ? 0 : Math.max(0, Math.ceil(left / DAY_MS));
}

/** How recently the key was checked: "just now", "today", or a relative time. */
export function checkedSince(
  at: string | null | undefined,
  now: Date,
): 'never' | 'now' | 'today' | 'ago' {
  if (!at) return 'never';
  const then = new Date(at);
  if (Number.isNaN(then.getTime())) return 'never';
  if (now.getTime() - then.getTime() < 60_000) return 'now';
  return then.toDateString() === now.toDateString() ? 'today' : 'ago';
}

/** The trial can be started only while the install is on Free. */
export const canStartTrial = (license: Pick<LicenseView, 'state'>) =>
  license.state === 'free';

/** The key was typed in Settings, so Settings can remove it. */
export const canRemoveKey = (license: Pick<LicenseView, 'state' | 'source'>) =>
  license.source === 'app' && license.state !== 'free';

/** Billing exists: the subscription is paid, even if the card failed. */
export const isPaid = (license: Pick<LicenseView, 'state'>) =>
  license.state === 'active' || license.state === 'grace';

/** What the License page says above the plan. */
export type Notice =
  | 'grace'
  | 'offline'
  | 'unreachable'
  | 'past_due'
  | 'card'
  | 'renews';

/** How long before a renewal the page starts to announce it. */
const RENEWS_SOON_MS = 3 * DAY_MS;

type Standing = Pick<
  LicenseView,
  | 'state'
  | 'source'
  | 'offline'
  | 'key_in_use'
  | 'past_due'
  | 'cancels'
  | 'card_expiring'
  | 'renews_at'
>;

/** Off only because the key could not be checked for too long: not over. */
export const isUnreachable = (
  license: Pick<LicenseView, 'state' | 'offline' | 'key_in_use'>,
) => license.state === 'expired' && license.offline && !license.key_in_use;

/** Milliseconds until the paid period ends; none without a date. */
const untilRenewal = (license: Pick<LicenseView, 'renews_at'>, now: Date) =>
  license.renews_at
    ? new Date(license.renews_at).getTime() - now.getTime()
    : null;

/**
 * The one notice the License page shows. While the last check could not reach
 * the license service, whether a payment is still due is unknown and billing
 * cannot open either.
 */
export function noticeFor(license: Standing, now: Date): Notice | null {
  if (license.key_in_use) return null;
  if (license.state === 'grace') return 'grace';
  if (isUnreachable(license)) return 'unreachable';
  if (license.offline) return 'offline';
  if (license.past_due) return 'past_due';
  if (license.state !== 'active' || license.cancels) return null;
  if (license.card_expiring) return 'card';
  const left = untilRenewal(license, now);
  return left !== null && left > 0 && left <= RENEWS_SOON_MS ? 'renews' : null;
}

/** How the plan card words the license: its state, told apart where it helps. */
export function lineState(
  license: Standing,
  now: Date,
):
  | LicenseView['state']
  | 'in_use'
  | 'past_due'
  | 'cancels'
  | 'renewing'
  | 'unreachable'
  | 'expired_server' {
  if (license.key_in_use) return 'in_use';
  // `renews_at` is then the end of a period nobody has paid for.
  if (license.past_due) return 'past_due';
  if (license.state === 'active') {
    if (license.cancels) return 'cancels';
    const left = untilRenewal(license, now);
    // The date has passed and the news of the payment is still to come.
    return left !== null && left <= 0 ? 'renewing' : 'active';
  }
  if (isUnreachable(license)) return 'unreachable';
  return license.state === 'expired' && license.source === 'server'
    ? 'expired_server'
    : license.state;
}

/** A key can be typed where there is none, or in place of one that is over. */
export const canEnterKey = (license: Pick<LicenseView, 'state' | 'source'>) =>
  license.source === 'none' ||
  (license.source === 'app' && license.state === 'expired');

export const hasKey = (license: Pick<LicenseView, 'source'>) =>
  license.source !== 'none';

/** What the plus features list counts: the codes that are on. */
export function countOn(features: Record<string, boolean>): number {
  return Object.values(features).filter(Boolean).length;
}

/**
 * The feature rows, in the frames' order. GitHub and GitLab are one gate, so
 * both rows read `github`.
 */
export const FEATURE_ROWS = [
  { name: 'team', code: 'team' },
  { name: 'roles', code: 'roles' },
  { name: 'sso', code: 'sso' },
  { name: 'alerts', code: 'alerts' },
  { name: 'metricMonitors', code: 'metric_monitors' },
  { name: 'github', code: 'github' },
  { name: 'gitlab', code: 'github' },
  { name: 'retention', code: 'retention' },
  { name: 'quotas', code: 'quotas' },
  { name: 'monitors', code: 'monitors' },
  { name: 'replay', code: 'replay' },
] as const;

/** A key typed into the dialog: the server's refusal, as the page words it. */
export type KeyRefusal = 'invalid_key' | 'key_in_use';

export function keyRefusal(message: string): KeyRefusal | null {
  return message === 'invalid_key' || message === 'key_in_use' ? message : null;
}

/** Where a key that is not held here is managed: no portal session exists yet. */
export const BILLING_LOGIN_URL = 'https://creem.io/portal/login';

/** Days left of a trial that is about to end, or of a key released from here. */
export type Countdown = { kind: 'trial' | 'grace'; days: number };

const WARN_DAYS = 7;

/** The slim bar: a trial ending within a week, or a key about to stop here. */
export function bannerFor(
  license: Pick<LicenseView, 'state' | 'trial_ends_at' | 'grace_ends_at'>,
  now: Date,
): Countdown | null {
  if (license.state === 'grace') {
    return { kind: 'grace', days: daysUntil(license.grace_ends_at, now) };
  }
  if (license.state !== 'trial') return null;
  const days = daysUntil(license.trial_ends_at, now);
  return days <= WARN_DAYS ? { kind: 'trial', days } : null;
}

/** One dismissal per kind and per deadline: a new trial or release shows the bar again. */
export function bannerDismissKey(
  license: Pick<LicenseView, 'trial_ends_at' | 'grace_ends_at'>,
  kind: Countdown['kind'],
): string {
  const ends = kind === 'grace' ? license.grace_ends_at : license.trial_ends_at;
  return `rustrak:plus-banner:${kind}:${ends ?? ''}`;
}

/** Days left on the sidebar's chip: shown for the whole trial. */
export function trialChipDays(
  license: Pick<LicenseView, 'state' | 'trial_ends_at'>,
  now: Date,
): number | null {
  return license.state === 'trial'
    ? daysUntil(license.trial_ends_at, now)
    : null;
}

/** A gate is shut until the license says it is on. */
export const isLocked = (
  license: Pick<LicenseView, 'features'> | undefined,
  code: string,
) => license !== undefined && license.features[code] !== true;
