import assert from 'node:assert/strict';
import { test } from 'node:test';
import { type Fetch, handle } from '../_license/proxy.ts';
import { configOf, keyForTransaction } from './config.ts';
import type { Plus } from './plus.ts';
import { parseSignature, sign, verifySignature } from './signature.ts';
import { memoryStore, type PaddleEnv, type Row } from './store.ts';
import {
  handleWebhook,
  newKey,
  PLUS_KEY,
  type Random,
  statusOf,
} from './webhook.ts';

const SECRET = 'pdl_ntfset_test_fake';
const env: PaddleEnv = {
  PADDLE_ENV: 'sandbox',
  PADDLE_API_KEY: 'pdl_sdbx_apikey_test_fake',
  PADDLE_CLIENT_TOKEN: 'test_fake_client_token',
  PADDLE_WEBHOOK_SECRET: SECRET,
  PADDLE_PRICE_MONTHLY: 'pri_m',
  PADDLE_PRICE_SIX_MONTHLY: 'pri_6',
  PADDLE_PRICE_YEARLY: 'pri_y',
};
const NOW = new Date('2026-12-17T12:00:00Z');
const TS = Math.floor(NOW.getTime() / 1000);
const KEY = `S3P-${'A'.repeat(32)}`;
const TXN = 'txn_01aaaaaaaaaaaaaaaaaaaaaaaa';
const zeros: Random = (bytes) => bytes.fill(0);

const row = (over: Partial<Row> = {}): Row => ({
  key: KEY,
  subscription_id: 'sub_1',
  customer_id: 'ctm_1',
  transaction_id: TXN,
  price_id: 'pri_y',
  plan: 'yearly',
  status: 'active',
  expires_at: '2027-12-17T00:00:00.000Z',
  instance_id: null,
  last_event_at: '2026-12-17T10:00:00.000Z',
  created_at: '2026-12-17T10:00:00.000Z',
  updated_at: '2026-12-17T10:00:00.000Z',
  ...over,
});

async function deliver(
  store: ReturnType<typeof memoryStore>,
  event: Record<string, unknown>,
) {
  const body = JSON.stringify(event);
  const header = `ts=${TS};h1=${await sign(SECRET, TS, body)}`;
  return handleWebhook(env, store, zeros, header, body, NOW);
}

const txnEvent = (over: Record<string, unknown> = {}) => ({
  event_id: 'evt_txn_1',
  event_type: 'transaction.completed',
  occurred_at: '2026-12-17T11:00:00Z',
  data: {
    id: TXN,
    subscription_id: 'sub_1',
    customer_id: 'ctm_1',
    status: 'completed',
    billing_period: {
      starts_at: '2026-12-17T11:00:00Z',
      ends_at: '2027-01-17T11:00:00Z',
    },
    items: [{ price: { id: 'pri_m' } }],
    ...over,
  },
});

const subEvent = (
  eventId: string,
  occurredAt: string,
  data: Record<string, unknown>,
) => ({
  event_id: eventId,
  event_type: `subscription.${data.status === 'active' ? 'updated' : data.status}`,
  occurred_at: occurredAt,
  data: { id: 'sub_1', customer_id: 'ctm_1', ...data },
});

test('a signature over the exact body verifies, anything else does not', async () => {
  const body = '{"event_id":"evt_1"}';
  const h1 = await sign(SECRET, TS, body);
  assert.equal(
    await verifySignature(SECRET, `ts=${TS};h1=${h1}`, body, TS),
    true,
  );
  assert.equal(
    await verifySignature(
      SECRET,
      `ts=${TS};h1=${'0'.repeat(64)};h1=${h1}`,
      body,
      TS,
    ),
    true,
  );
  assert.equal(
    await verifySignature(SECRET, `ts=${TS};h1=${h1}`, `${body} `, TS),
    false,
  );
  assert.equal(
    await verifySignature('other', `ts=${TS};h1=${h1}`, body, TS),
    false,
  );
  assert.equal(
    await verifySignature(SECRET, `ts=${TS};h1=${h1}`, body, TS + 6),
    false,
  );
  assert.equal(
    await verifySignature(undefined, `ts=${TS};h1=${h1}`, body, TS),
    false,
  );
  assert.equal(parseSignature('h1=abc'), null);
  assert.equal(parseSignature(null), null);
});

test('an unsigned delivery is refused and changes nothing', async () => {
  const store = memoryStore();
  const body = JSON.stringify(txnEvent());
  const out = await handleWebhook(env, store, zeros, 'ts=1;h1=00', body, NOW);
  assert.equal(out.status, 401);
  assert.equal(store.rows.length, 0);
});

test('transaction.completed mints one key and a redelivery is ignored', async () => {
  const store = memoryStore();
  assert.equal((await deliver(store, txnEvent())).status, 200);
  assert.equal((await deliver(store, txnEvent())).status, 200);
  assert.equal(store.rows.length, 1);
  const [minted] = store.rows;
  assert.match(minted.key, PLUS_KEY);
  assert.equal(minted.plan, 'monthly');
  assert.equal(minted.status, 'active');
  assert.equal(minted.expires_at, '2027-01-17T11:00:00.000Z');
  assert.deepEqual((await keyForTransaction(store, TXN)).body, {
    key: minted.key,
    plan: 'monthly',
  });
});

test('a renewal extends the existing key instead of minting another', async () => {
  const store = memoryStore([row({ expires_at: '2027-01-17T11:00:00.000Z' })]);
  await deliver(
    store,
    txnEvent({
      id: 'txn_01bbbbbbbbbbbbbbbbbbbbbbbb',
      billing_period: {
        starts_at: '2027-01-17T11:00:00Z',
        ends_at: '2027-02-17T11:00:00Z',
      },
    }),
  );
  assert.equal(store.rows.length, 1);
  assert.equal(store.rows[0].expires_at, '2027-02-17T11:00:00.000Z');
  assert.equal(store.rows[0].transaction_id, TXN);
});

test('subscription statuses map to active or expired', () => {
  for (const s of ['active', 'trialing', 'past_due'])
    assert.equal(statusOf(s), 'active');
  for (const s of ['paused', 'canceled']) assert.equal(statusOf(s), 'expired');
  assert.equal(statusOf('nope'), null);
});

test('subscription events update the row and older ones are ignored', async () => {
  const store = memoryStore([row()]);
  await deliver(
    store,
    subEvent('evt_2', '2026-12-17T11:30:00Z', {
      status: 'canceled',
      current_billing_period: null,
    }),
  );
  assert.equal(store.rows[0].status, 'expired');
  assert.equal(store.rows[0].expires_at, '2027-12-17T00:00:00.000Z');
  // Arrives late: occurred before the cancellation.
  await deliver(
    store,
    subEvent('evt_1', '2026-12-17T11:00:00Z', {
      status: 'active',
      current_billing_period: {
        starts_at: '2026-12-17T00:00:00Z',
        ends_at: '2028-01-01T00:00:00Z',
      },
    }),
  );
  assert.equal(store.rows[0].status, 'expired');
  await deliver(
    store,
    subEvent('evt_3', '2026-12-17T11:45:00Z', {
      status: 'active',
      current_billing_period: {
        starts_at: '2026-12-17T00:00:00Z',
        ends_at: '2028-01-01T00:00:00Z',
      },
      items: [{ price: { id: 'pri_6' } }],
    }),
  );
  assert.equal(store.rows[0].status, 'active');
  assert.equal(store.rows[0].expires_at, '2028-01-01T00:00:00.000Z');
  assert.equal(store.rows[0].plan, 'six_monthly');
});

test('unrelated events are acknowledged without touching the store', async () => {
  const store = memoryStore([row()]);
  const out = await deliver(store, {
    ...txnEvent(),
    event_type: 'customer.updated',
  });
  assert.equal(out.status, 200);
  assert.deepEqual(store.rows[0], row());
});

function plusOf(store: ReturnType<typeof memoryStore>): Plus {
  return { env, store, random: zeros, now: () => NOW };
}

const noFetch: Fetch = async () => {
  throw new Error('no network expected');
};

test('S3P keys go to D1, never to Creem, and unknown ones are invalid', async () => {
  const store = memoryStore([row()]);
  const plus = plusOf(store);
  const creemEnv = { CREEM_API_KEY: 'creem_test_fake' };
  const unknown = await handle(
    creemEnv,
    noFetch,
    'validate',
    { key: `S3P-${'B'.repeat(32)}`, instance_id: 'ins_x' },
    plus,
  );
  assert.deepEqual(unknown, { status: 404, body: { error: 'invalid_key' } });
  const noDb = await handle(creemEnv, noFetch, 'validate', {
    key: KEY,
    instance_id: 'i',
  });
  assert.equal(noDb.status, 502);
});

test('activate binds one install; a second is key_in_use; deactivate frees it', async () => {
  const store = memoryStore([row()]);
  const plus = plusOf(store);
  const first = await handle(
    {},
    noFetch,
    'activate',
    { key: KEY, instance_name: 'a' },
    plus,
  );
  assert.equal(first.status, 200);
  const instance = first.body?.instance_id as string;
  assert.match(instance, /^ins_/);
  assert.deepEqual(first.body, {
    status: 'active',
    instance_id: instance,
    expires_at: '2027-12-17T00:00:00.000Z',
    plan: 'yearly',
  });
  const second = await handle(
    {},
    noFetch,
    'activate',
    { key: KEY, instance_name: 'b' },
    plus,
  );
  assert.deepEqual(second, { status: 409, body: { error: 'key_in_use' } });
  const other = await handle(
    {},
    noFetch,
    'validate',
    { key: KEY, instance_id: 'ins_other' },
    plus,
  );
  assert.deepEqual(other, { status: 400, body: { error: 'invalid_key' } });
  const valid = await handle(
    {},
    noFetch,
    'validate',
    { key: KEY, instance_id: instance },
    plus,
  );
  assert.equal(valid.body?.status, 'active');
  const off = await handle(
    {},
    noFetch,
    'deactivate',
    { key: KEY, instance_id: instance },
    plus,
  );
  assert.equal(off.body?.status, 'inactive');
  assert.equal(store.rows[0].instance_id, null);
  const again = await handle(
    {},
    noFetch,
    'activate',
    { key: KEY, instance_name: 'b' },
    plus,
  );
  assert.equal(again.status, 200);
});

test('portal opens a Paddle portal session for the bound install', async () => {
  const store = memoryStore([row({ instance_id: 'ins_1' })]);
  const seen: { url: string; body: unknown; auth: string }[] = [];
  const fetchFn: Fetch = async (url, init) => {
    seen.push({
      url,
      body: JSON.parse(String(init.body)),
      auth: new Headers(init.headers).get('authorization') ?? '',
    });
    return new Response(
      JSON.stringify({
        data: { urls: { general: { overview: 'https://portal.invalid/o' } } },
      }),
      { status: 201 },
    );
  };
  const out = await handle(
    {},
    fetchFn,
    'portal',
    { key: KEY, instance_id: 'ins_1' },
    plusOf(store),
  );
  assert.equal(out.body?.url, 'https://portal.invalid/o');
  assert.equal(
    seen[0].url,
    'https://sandbox-api.paddle.com/customers/ctm_1/portal-sessions',
  );
  assert.deepEqual(seen[0].body, { subscription_ids: ['sub_1'] });
  assert.ok(seen[0].auth.startsWith('Bearer '));
  const unbound = await handle(
    {},
    fetchFn,
    'portal',
    { key: KEY, instance_id: 'ins_2' },
    plusOf(store),
  );
  assert.equal(unbound.status, 400);
});

test('key lookup validates the txn id and config exposes only public values', async () => {
  const store = memoryStore();
  assert.equal((await keyForTransaction(store, 'bad id')).status, 400);
  assert.equal((await keyForTransaction(store, TXN)).status, 404);
  const config = configOf(env).body as Record<string, unknown>;
  assert.deepEqual(Object.keys(config).sort(), [
    'clientToken',
    'environment',
    'prices',
  ]);
  assert.equal(configOf({}).status, 503);
});

test('new keys are S3P- and 32 base32 characters', () => {
  const key = newKey((b) => crypto.getRandomValues(b));
  assert.match(key, PLUS_KEY);
  assert.equal(key.length, 36);
});
