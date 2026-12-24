// When a Plus subscription ends, and what its owner is told before it does.
//
// The three days a failed payment may stay unpaid are counted here: Paddle's
// own recovery runs for weeks, and its settings are shared with another
// product. Nothing here runs on a timer. A key is looked at when its server
// asks about it or when Paddle sends an event for it.

import type { Fetch } from '../_license/proxy.ts';
import { endsAt, type Fields, record, statusOf } from './entity.ts';
import { cancelSubscription } from './refund.ts';
import {
  API_BASE,
  environmentOf,
  type PaddleEnv,
  type Patch,
  type Row,
  type Store,
} from './store.ts';

const DAY = 86_400_000;
/** How long a failed payment may stay unpaid. */
const UNPAID_MS = 3 * DAY;
/** How long the news of a paid renewal may take to reach us. */
const LATE_MS = 3 * DAY;
/** How long before a renewal the card is looked at. */
const SOON_MS = 3 * DAY;
/** A server waits 10 seconds for its answer, and Paddle is asked twice. */
const PADDLE_WAIT_MS = 3000;

const reached = (at: string | null | undefined, now: Date, more: number) =>
  typeof at === 'string' && now.getTime() >= Date.parse(at) + more;

const unpaid = (row: Row, now: Date) =>
  reached(row.past_due_since, now, UNPAID_MS);

/** Whether the subscription is over, so the key turns Plus on nowhere. */
export function hasEnded(row: Row, now: Date): boolean {
  return (
    row.status !== 'active' ||
    unpaid(row, now) ||
    reached(row.expires_at, now, row.cancels ? 0 : LATE_MS)
  );
}

/** What a subscription says of its renewal, once 0004 added the columns. */
export function renewalPatch(row: Row, data: Fields, at: string): Patch {
  if (row.past_due_since === undefined) return {};
  const next = record(data.scheduled_change)?.action;
  return {
    // Later events about the same failed payment do not move it.
    past_due_since:
      data.status === 'past_due' ? (row.past_due_since ?? at) : null,
    cancels:
      data.status === 'canceled' || next === 'cancel' || next === 'pause'
        ? 1
        : 0,
  };
}

/** A payment went through: nothing is overdue any more. */
export const paidPatch = (row: Row): Patch =>
  row.past_due_since === undefined ? {} : { past_due_since: null };

const inTime =
  (fetchFn: Fetch): Fetch =>
  (url, init) =>
    fetchFn(url, { ...init, signal: AbortSignal.timeout(PADDLE_WAIT_MS) });

/** The `data` of a Paddle GET; null when it could not be read. */
async function read(
  env: PaddleEnv,
  fetchFn: Fetch,
  path: string,
): Promise<unknown> {
  const environment = environmentOf(env);
  const token = env.PADDLE_API_KEY?.trim();
  if (!environment || !token) return null;
  try {
    const response = await inTime(fetchFn)(`${API_BASE[environment]}${path}`, {
      method: 'GET',
      headers: { authorization: `Bearer ${token}` },
    });
    return response.ok ? (record(await response.json())?.data ?? null) : null;
  } catch {
    return null;
  }
}

/**
 * The row after asking Paddle about a key that only our clock has ended. A
 * payment whose event is late keeps it on, and a renewal that stayed unpaid is
 * canceled. Whatever fails here, the key stays ended and the next look at it
 * tries again.
 */
export async function settle(
  env: PaddleEnv,
  store: Store,
  fetchFn: Fetch,
  row: Row,
  now: Date,
): Promise<Row> {
  if (row.status !== 'active' || !hasEnded(row, now)) return row;
  const path = `/subscriptions/${encodeURIComponent(row.subscription_id)}`;
  const data = record(await read(env, fetchFn, path));
  const status = statusOf(data?.status);
  if (!data || !status) return row;
  const at = now.toISOString();
  const patch: Patch = {
    status,
    expires_at: endsAt(data.current_billing_period) ?? row.expires_at,
    // Events from before this answer have nothing to add to it.
    last_event_at: at,
    updated_at: at,
    ...renewalPatch(row, data, at),
  };
  if (
    data.status === 'past_due' &&
    unpaid({ ...row, ...patch }, now) &&
    (await cancelSubscription(env, inTime(fetchFn), row.subscription_id)) ===
      null
  ) {
    patch.status = 'expired';
  }
  await store.update(row.key, patch);
  return { ...row, ...patch };
}

const first = (list: unknown) => record(Array.isArray(list) ? list[0] : null);

/**
 * Whether the card will have expired by the renewal. Paddle names no card on a
 * subscription, but its latest completed payment does, and changing the card
 * completes one for nothing. Whatever cannot be read says no.
 */
async function cardExpires(
  env: PaddleEnv,
  fetchFn: Fetch,
  row: Row & { expires_at: string },
): Promise<boolean> {
  const query = new URLSearchParams({
    subscription_id: row.subscription_id,
    status: 'completed',
    order_by: 'created_at[DESC]',
    per_page: '1',
  });
  const latest = first(await read(env, fetchFn, `/transactions?${query}`));
  // Its attempts come newest first, so this is the one that completed it.
  const method = record(first(latest?.payments)?.method_details);
  const card = method?.type === 'card' ? record(method.card) : null;
  const month = card?.expiry_month;
  const year = card?.expiry_year;
  if (typeof month !== 'number' || typeof year !== 'number') return false;
  // A card works to the end of its month, and `Date.UTC` counts them from 0.
  return Date.UTC(year, month) <= Date.parse(row.expires_at);
}

/** `card_expiring` in the last days before a renewal its card won't survive. */
export async function cardNotice(
  env: PaddleEnv,
  fetchFn: Fetch,
  row: Row,
  now: Date,
): Promise<{ card_expiring?: true }> {
  const { expires_at } = row;
  const renews = !row.past_due_since && !row.cancels && !hasEnded(row, now);
  if (!renews || !expires_at || !reached(expires_at, now, -SOON_MS)) return {};
  return (await cardExpires(env, fetchFn, { ...row, expires_at }))
    ? { card_expiring: true }
    : {};
}
