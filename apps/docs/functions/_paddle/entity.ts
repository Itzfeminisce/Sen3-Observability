// Reads Paddle's entities, from a webhook or its API, without trusting them.

import type { KeyStatus } from './store.ts';

export type Fields = Record<string, unknown>;

export const record = (value: unknown): Fields | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Fields)
    : null;

export function iso(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const time = Date.parse(value);
  return Number.isNaN(time) ? null : new Date(time).toISOString();
}

export const endsAt = (period: unknown) => iso(record(period)?.ends_at);

/** Paddle's subscription status as a key status; the expiry drives the rest. */
export function statusOf(paddleStatus: unknown): KeyStatus | null {
  if (
    paddleStatus === 'active' ||
    paddleStatus === 'trialing' ||
    paddleStatus === 'past_due'
  ) {
    return 'active';
  }
  if (paddleStatus === 'paused' || paddleStatus === 'canceled') {
    return 'expired';
  }
  return null;
}
