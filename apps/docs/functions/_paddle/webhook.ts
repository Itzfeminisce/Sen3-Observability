// Paddle Billing webhooks to Plus key rows. Pure over an injected store,
// clock and randomness. It never logs.

import type { Fetch } from '../_license/proxy.ts';
import { cancelSubscription, isRevoked, latestPayment } from './refund.ts';
import { verifySignature } from './signature.ts';
import {
  type KeyStatus,
  type PaddleEnv,
  planOfPrice,
  type Row,
  type Store,
} from './store.ts';

export type Random = (
  bytes: Uint8Array<ArrayBuffer>,
) => Uint8Array<ArrayBuffer>;
export type Reply = { status: number; body: Record<string, unknown> | null };
/** `created` is the key row a transaction.completed just minted. */
export type WebhookReply = Reply & { created?: Row };

const BASE32 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
export const PLUS_KEY = /^S3P-[A-Z2-7]{32}$/;

/** `S3P-` and 32 base32 characters: 160 random bits. */
export function newKey(random: Random): string {
  const bytes = random(new Uint8Array(32));
  // 256 is a multiple of 32, so masking keeps every character equally likely.
  return `S3P-${Array.from(bytes, (b) => BASE32[b & 31]).join('')}`;
}

const SUBSCRIPTION_EVENTS = new Set([
  'subscription.created',
  'subscription.updated',
  'subscription.activated',
  'subscription.trialing',
  'subscription.past_due',
  'subscription.paused',
  'subscription.canceled',
  'subscription.resumed',
]);

const ADJUSTMENT_EVENTS = new Set(['adjustment.created', 'adjustment.updated']);

// The rest (credits, chargeback warnings) never touch a key.
const ADJUSTMENT_ACTIONS = new Set([
  'refund',
  'chargeback',
  'chargeback_reverse',
]);

/** Paddle's subscription status as a key status; the expiry drives grace. */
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

type Fields = Record<string, unknown>;

const record = (value: unknown): Fields | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Fields)
    : null;

const id = (value: unknown): string | null =>
  typeof value === 'string' && value.length > 0 && value.length <= 64
    ? value
    : null;

function iso(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const time = Date.parse(value);
  return Number.isNaN(time) ? null : new Date(time).toISOString();
}

function firstPriceId(env: PaddleEnv, data: Fields): string | null {
  const items = Array.isArray(data.items) ? data.items : [];
  const ids = items.map((item) => id(record(record(item)?.price)?.id));
  // The Paddle account is shared, so prefer the item that is a Sen3 Plus price.
  return ids.find((priceId) => planOfPrice(env, priceId)) ?? ids[0] ?? null;
}

const endsAt = (period: unknown) => iso(record(period)?.ends_at);

/** The past due flag to write; nothing while the table lacks the column. */
const pastDue = (row: Row, on: boolean) =>
  row.past_due === undefined ? {} : { past_due: on ? 1 : 0 };

const ok: Reply = { status: 200, body: { ok: true } };

async function onTransaction(
  env: PaddleEnv,
  store: Store,
  random: Random,
  data: Fields,
  at: string,
  now: string,
): Promise<Row | null> {
  const subscriptionId = id(data.subscription_id);
  const transactionId = id(data.id);
  const customerId = id(data.customer_id);
  if (!subscriptionId || !transactionId || !customerId) return null;
  const priceId = firstPriceId(env, data);
  const plan = planOfPrice(env, priceId);
  const expiresAt = endsAt(data.billing_period);
  const existing = await store.bySubscription(subscriptionId);
  if (!existing) {
    if (!plan) return null;
    const created: Row = {
      key: newKey(random),
      subscription_id: subscriptionId,
      customer_id: customerId,
      transaction_id: transactionId,
      price_id: priceId,
      plan,
      status: 'active',
      expires_at: expiresAt,
      instance_id: null,
      last_event_at: at,
      created_at: now,
      updated_at: now,
    };
    await store.insert(created);
    return created;
  }
  if (at < existing.last_event_at) return null;
  await store.update(existing.key, {
    status: 'active',
    // A renewal only ever moves the expiry forward.
    expires_at:
      expiresAt && (!existing.expires_at || expiresAt > existing.expires_at)
        ? expiresAt
        : existing.expires_at,
    price_id: priceId ?? existing.price_id,
    plan: plan ?? existing.plan,
    last_event_at: at,
    updated_at: now,
    // Changing the card can complete a zero-value transaction: nothing is paid.
    ...(data.origin === 'subscription_payment_method_change'
      ? {}
      : pastDue(existing, false)),
  });
  return null;
}

async function onSubscription(
  env: PaddleEnv,
  store: Store,
  data: Fields,
  at: string,
  now: string,
): Promise<void> {
  const subscriptionId = id(data.id);
  const status = statusOf(data.status);
  if (!subscriptionId || !status) return;
  // The key is minted by transaction.completed; until then there is no row.
  const row = await store.bySubscription(subscriptionId);
  if (!row || at < row.last_event_at) return;
  const priceId = firstPriceId(env, data);
  const plan = planOfPrice(env, priceId);
  await store.update(row.key, {
    status,
    expires_at: endsAt(data.current_billing_period) ?? row.expires_at,
    price_id: priceId ?? row.price_id,
    plan: plan ?? row.plan,
    last_event_at: at,
    updated_at: now,
    ...pastDue(row, data.status === 'past_due'),
  });
}

/** Remembers which payment covers the current period, for a later refund. */
async function onPayment(store: Store, data: Fields): Promise<void> {
  const subscriptionId = id(data.subscription_id);
  const transactionId = id(data.id);
  const periodStart = iso(record(data.billing_period)?.starts_at);
  // Changing the card can complete a zero-value transaction.
  if (data.origin === 'subscription_payment_method_change') return;
  if (!subscriptionId || !transactionId || !periodStart) return;
  const items = Array.isArray(data.items) ? data.items.length : 1;
  await store.paid(subscriptionId, transactionId, periodStart, items);
}

/** Line items an adjustment covers in full; null is the whole transaction. */
function fullItems(data: Fields): number | null {
  if (data.type === 'full') return null;
  const items = Array.isArray(data.items) ? data.items.map(record) : [];
  return new Set(
    items.filter((item) => item?.type === 'full').map((item) => item?.item_id),
  ).size;
}

async function onAdjustment(
  store: Store,
  data: Fields,
  at: string,
  now: string,
): Promise<void> {
  const adjustmentId = id(data.id);
  const transactionId = id(data.transaction_id);
  const action = id(data.action);
  const status = id(data.status);
  if (!adjustmentId || !transactionId || !action || !status) return;
  if (!ADJUSTMENT_ACTIONS.has(action)) return;
  await store.adjust({
    adjustment_id: adjustmentId,
    transaction_id: transactionId,
    action,
    status,
    full_items: fullItems(data),
    occurred_at: at,
  });
  const reversal =
    status === 'reversed' ||
    (action === 'chargeback_reverse' && status === 'approved');
  const subscriptionId = id(data.subscription_id);
  if (!reversal || !subscriptionId) return;
  const row = await store.bySubscription(subscriptionId);
  if (!row?.expires_at || at < row.last_event_at) return;
  if (latestPayment(row) !== transactionId || (await isRevoked(store, row)))
    return;
  // The payment stands again, but its subscription was canceled: the key runs
  // to the end of the period that was paid for.
  await store.update(row.key, {
    status: 'active',
    last_event_at: at,
    updated_at: now,
  });
}

/** The Plus row a payment or adjustment belongs to, if its key is revoked. */
async function revokedRow(store: Store, data: Fields): Promise<Row | null> {
  const subscriptionId = id(data.subscription_id);
  const row = subscriptionId && (await store.bySubscription(subscriptionId));
  return row && (await isRevoked(store, row)) ? row : null;
}

/** Applies one verified, parsed event to the store. */
export async function applyEvent(
  env: PaddleEnv,
  store: Store,
  random: Random,
  event: unknown,
  now: Date,
  fetchFn: Fetch,
): Promise<WebhookReply> {
  const fields = record(event);
  const eventId = id(fields?.event_id);
  const type = fields?.event_type;
  const at = iso(fields?.occurred_at);
  const data = record(fields?.data);
  if (!eventId || typeof type !== 'string' || !at || !data) {
    return { status: 400, body: { error: 'invalid_event' } };
  }
  const relevant =
    type === 'transaction.completed' ||
    SUBSCRIPTION_EVENTS.has(type) ||
    ADJUSTMENT_EVENTS.has(type);
  if (!relevant || (await store.seen(eventId))) return ok;
  const stamp = now.toISOString();
  let created: Row | null = null;
  if (type === 'transaction.completed') {
    created = await onTransaction(env, store, random, data, at, stamp);
    await onPayment(store, data);
  } else if (ADJUSTMENT_EVENTS.has(type)) {
    await onAdjustment(store, data, at, stamp);
  } else {
    await onSubscription(env, store, data, at, stamp);
  }
  // The account also sells other products: without a Plus row nothing is
  // canceled. A subscription's own events carry no subscription_id.
  const revoked = await revokedRow(store, data);
  if (revoked) {
    created = null;
    const failed = await cancelSubscription(
      env,
      fetchFn,
      revoked.subscription_id,
    );
    // The key is already off. Not remembering the event makes Paddle send it
    // again, so the cancel is retried.
    if (failed) {
      return { status: 502, body: { error: 'unavailable', paddle: failed } };
    }
  }
  await store.remember(eventId);
  return created ? { ...ok, created } : ok;
}

/** One webhook delivery: signature first, then the event. */
export async function handleWebhook(
  env: PaddleEnv,
  store: Store,
  random: Random,
  header: string | null,
  rawBody: string,
  now: Date,
  fetchFn: Fetch,
): Promise<WebhookReply> {
  const signed = await verifySignature(
    env.PADDLE_WEBHOOK_SECRET,
    header,
    rawBody,
    Math.floor(now.getTime() / 1000),
  );
  if (!signed) return { status: 401, body: { error: 'invalid_signature' } };
  let event: unknown;
  try {
    event = JSON.parse(rawBody);
  } catch {
    return { status: 400, body: { error: 'invalid_event' } };
  }
  return applyEvent(env, store, random, event, now, fetchFn);
}
