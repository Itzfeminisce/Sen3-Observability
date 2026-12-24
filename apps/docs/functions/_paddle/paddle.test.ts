import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync, type SQLInputValue } from 'node:sqlite';
import { test } from 'node:test';
import { type Fetch, handle } from '../_license/proxy.ts';
import { configOf, keyForTransaction } from './config.ts';
import { statusOf } from './entity.ts';
import { resendKeyForTransaction, sendKeyEmail } from './mail.ts';
import type { Plus } from './plus.ts';
import { parseSignature, sign, verifySignature } from './signature.ts';
import {
  type D1,
  d1Store,
  memoryStore,
  type PaddleEnv,
  type Row,
  type Store,
} from './store.ts';
import { handleWebhook, newKey, PLUS_KEY, type Random } from './webhook.ts';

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
  store: Store,
  event: Record<string, unknown>,
  fetchFn: Fetch = noFetch,
) {
  const body = JSON.stringify(event);
  const header = `ts=${TS};h1=${await sign(SECRET, TS, body)}`;
  return handleWebhook(env, store, zeros, header, body, NOW, fetchFn);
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
  const out = await handleWebhook(
    env,
    store,
    zeros,
    'ts=1;h1=00',
    body,
    NOW,
    noFetch,
  );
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

test('a purchase of another product on the shared account mints nothing', async () => {
  const store = memoryStore();
  const foreign = { items: [{ price: { id: 'pri_other' } }] };
  const out = await deliver(store, txnEvent(foreign));
  assert.equal(out.status, 200);
  assert.equal(out.created, undefined);
  assert.equal(store.rows.length, 0);
  assert.equal(await store.seen('evt_txn_1'), true);
  await deliver(
    store,
    subEvent('evt_foreign_sub', '2026-12-17T12:00:00Z', {
      status: 'canceled',
      items: [{ price: { id: 'pri_other' } }],
    }),
  );
  assert.equal(store.rows.length, 0);
});

test('a Sen3 price in a later item still mints a key', async () => {
  const store = memoryStore();
  const out = await deliver(
    store,
    txnEvent({
      items: [{ price: { id: 'pri_other' } }, { price: { id: 'pri_y' } }],
    }),
  );
  assert.equal(out.created?.plan, 'yearly');
  assert.equal(store.rows.length, 1);
  assert.equal(store.rows[0].price_id, 'pri_y');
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

function plusOf(store: Store): Plus {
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

type Call = { url: string; init?: RequestInit };
const mailEnv: PaddleEnv = { ...env, RESEND_API_KEY: ' re_test_fake ' };
function mailFetch(paddle: Response, resend: Response) {
  const calls: Call[] = [];
  const fetchFn: Fetch = async (url, init) => {
    calls.push({ url: String(url), init });
    return String(url).startsWith('https://api.resend.com') ? resend : paddle;
  };
  return { calls, fetchFn };
}
const customer = () =>
  Response.json({ data: { id: 'ctm_1', email: 'buyer@example.test' } });

test('sendKeyEmail reads the Paddle email and posts to Resend', async () => {
  const { calls, fetchFn } = mailFetch(customer(), Response.json({ id: 'x' }));
  assert.deepEqual(await sendKeyEmail(mailEnv, fetchFn, row()), { ok: true });
  assert.equal(calls[0].url, 'https://sandbox-api.paddle.com/customers/ctm_1');
  assert.equal(
    (calls[0].init?.headers as Record<string, string>).authorization,
    'Bearer pdl_sdbx_apikey_test_fake',
  );
  const headers = calls[1].init?.headers as Record<string, string>;
  assert.equal(headers.authorization, 'Bearer re_test_fake');
  assert.equal(headers['idempotency-key'], `sen3-key-${KEY}`);
  const sent = JSON.parse(String(calls[1].init?.body));
  assert.deepEqual(sent.to, ['buyer@example.test']);
  assert.equal(sent.from, 'Sen3 <accounts@penv.cloud>');
  assert.equal(sent.subject, 'Your Sen3 Plus license key');
  assert.equal(sent.reply_to, 'accounts@penv.cloud');
  assert.ok(sent.text.includes(KEY) && sent.html.includes(KEY));
});

test('sendKeyEmail honours RESEND_FROM and skips without a Resend key', async () => {
  const a = mailFetch(customer(), Response.json({}));
  await sendKeyEmail(
    { ...mailEnv, RESEND_FROM: 'X <x@y.test>' },
    a.fetchFn,
    row(),
  );
  assert.equal(JSON.parse(String(a.calls[1].init?.body)).from, 'X <x@y.test>');
  const b = mailFetch(customer(), Response.json({}));
  assert.deepEqual(await sendKeyEmail(env, b.fetchFn, row()), {
    ok: false,
    code: 'not_configured',
  });
  assert.equal(b.calls.length, 0);
});

test('sendKeyEmail returns codes only', async () => {
  const paddleErr = Response.json(
    { error: { code: 'not_found', detail: 'buyer@example.test' } },
    { status: 404 },
  );
  assert.deepEqual(
    await sendKeyEmail(
      mailEnv,
      mailFetch(paddleErr, Response.json({})).fetchFn,
      row(),
    ),
    { ok: false, code: 'not_found' },
  );
  const resendErr = Response.json(
    { name: 'validation_error', message: 'buyer@example.test bad' },
    { status: 422 },
  );
  const out = await sendKeyEmail(
    mailEnv,
    mailFetch(customer(), resendErr).fetchFn,
    row(),
  );
  assert.deepEqual(out, { ok: false, code: 'validation_error' });
  const plain = await sendKeyEmail(
    mailEnv,
    mailFetch(customer(), new Response('x', { status: 500 })).fetchFn,
    row(),
  );
  assert.deepEqual(plain, { ok: false, code: 'resend_500' });
});

test('the webhook returns the created row only for a new key', async () => {
  const store = memoryStore();
  const first = await deliver(store, txnEvent());
  assert.equal(first.created?.transaction_id, TXN);
  const again = await deliver(store, txnEvent({ event_id: 'evt_txn_2' }));
  assert.equal(again.created, undefined);
});

test('resend endpoint core validates, looks up by txn and buckets the idempotency key', async () => {
  const store = memoryStore([row()]);
  const ok = () => mailFetch(customer(), Response.json({ id: 'x' }));
  assert.equal(
    (await resendKeyForTransaction(mailEnv, store, ok().fetchFn, 'bad', NOW))
      .status,
    400,
  );
  assert.equal(
    (
      await resendKeyForTransaction(
        mailEnv,
        memoryStore(),
        ok().fetchFn,
        TXN,
        NOW,
      )
    ).status,
    404,
  );
  assert.equal(
    (await resendKeyForTransaction(env, store, ok().fetchFn, TXN, NOW)).status,
    503,
  );
  const a = ok();
  const out = await resendKeyForTransaction(
    mailEnv,
    store,
    a.fetchFn,
    TXN,
    NOW,
  );
  assert.deepEqual(out, { status: 200, body: { sent: true } });
  const idem = (a.calls[1].init?.headers as Record<string, string>)[
    'idempotency-key'
  ];
  assert.equal(
    idem,
    `sen3-key-${KEY}-resend-${Math.floor(NOW.getTime() / 600000)}`,
  );
  const later = ok();
  await resendKeyForTransaction(
    mailEnv,
    store,
    later.fetchFn,
    TXN,
    new Date(NOW.getTime() + 9 * 60000),
  );
  const sameBucket = (later.calls[1].init?.headers as Record<string, string>)[
    'idempotency-key'
  ];
  assert.equal(sameBucket, idem);
  const bad = mailFetch(
    customer(),
    Response.json({ name: 'rate_limit_exceeded' }, { status: 429 }),
  );
  assert.deepEqual(
    await resendKeyForTransaction(mailEnv, store, bad.fetchFn, TXN, NOW),
    {
      status: 502,
      body: { error: 'send_failed', code: 'rate_limit_exceeded' },
    },
  );
});

/** D1's binding over a real SQLite database with the given migrations. */
function sqlite(...migrations: string[]) {
  const db = new DatabaseSync(':memory:');
  const migrate = (file: string) =>
    db.exec(
      readFileSync(
        new URL(`../../migrations/${file}`, import.meta.url),
        'utf8',
      ),
    );
  migrations.forEach(migrate);
  const statement = (sql: string, values: SQLInputValue[] = []) => ({
    bind: (...bound: unknown[]) => statement(sql, bound as SQLInputValue[]),
    first: async <T>() => (db.prepare(sql).get(...values) ?? null) as T | null,
    all: async <T>() => ({ results: db.prepare(sql).all(...values) as T[] }),
    run: async () => ({
      meta: { changes: Number(db.prepare(sql).run(...values).changes) },
    }),
  });
  const d1: D1 = { prepare: (sql) => statement(sql) };
  return { store: d1Store(d1), migrate };
}

const FIRST = '0001_paddle.sql';
const REFUNDS = '0002_refunds.sql';
const RENEWAL = 'txn_01bbbbbbbbbbbbbbbbbbbbbbbb';

const adjustment = (
  eventId: string,
  occurredAt: string,
  over: Record<string, unknown> = {},
) => ({
  event_id: eventId,
  event_type: 'adjustment.updated',
  occurred_at: occurredAt,
  data: {
    id: 'adj_1',
    action: 'refund',
    type: 'full',
    status: 'approved',
    transaction_id: TXN,
    subscription_id: 'sub_1',
    customer_id: 'ctm_1',
    items: [{ item_id: 'txnitm_1', type: 'full', amount: '1200' }],
    ...over,
  },
});

const renewal = (over: Record<string, unknown> = {}) => ({
  ...txnEvent({
    id: RENEWAL,
    billing_period: {
      starts_at: '2027-01-17T11:00:00Z',
      ends_at: '2027-02-17T11:00:00Z',
    },
    ...over,
  }),
  event_id: 'evt_renewal',
  occurred_at: '2027-01-17T11:05:00Z',
});

/** Paddle's API: records the calls and answers each with a fresh response. */
function paddleApi(answer = () => Response.json({ data: {} })) {
  const calls: Call[] = [];
  const fetchFn: Fetch = async (url, init) => {
    calls.push({ url, init });
    return answer();
  };
  return { calls, fetchFn };
}
const refusal = (code: string, status: number) => () =>
  Response.json({ error: { code, detail: 'ctm_1 detail' } }, { status });

/** What the license proxy tells the install that holds the key. */
async function license(store: Store, action = 'validate') {
  const out = await handle(
    {},
    noFetch,
    action,
    { key: KEY, instance_id: 'ins_1', instance_name: 'a' },
    plusOf(store),
  );
  return out.body?.status ?? out.body?.error;
}

const bought = async (store: Store, over: Partial<Row> = {}) => {
  await store.insert(row({ instance_id: 'ins_1', ...over }));
  await deliver(store, txnEvent());
};

for (const [name, open] of [
  ['memory', () => memoryStore()],
  ['SQLite', () => sqlite(FIRST, REFUNDS).store],
] as const) {
  test(`${name}: a full refund revokes the key once approved and cancels`, async () => {
    const store = open();
    await bought(store);
    const { calls, fetchFn } = paddleApi();
    const pending = {
      ...adjustment('evt_a1', '2026-12-18T10:00:00Z', {
        status: 'pending_approval',
      }),
      event_type: 'adjustment.created',
    };
    assert.equal((await deliver(store, pending, fetchFn)).status, 200);
    assert.equal(await license(store), 'active');
    assert.equal(calls.length, 0);

    const approved = adjustment('evt_a2', '2026-12-18T11:00:00Z');
    assert.equal((await deliver(store, approved, fetchFn)).status, 200);
    assert.equal(await license(store), 'disabled');
    assert.equal(await license(store, 'activate'), 'disabled');
    assert.equal(
      calls[0].url,
      'https://sandbox-api.paddle.com/subscriptions/sub_1/cancel',
    );
    assert.deepEqual(JSON.parse(String(calls[0].init?.body)), {
      effective_from: 'immediately',
    });

    await deliver(store, approved, fetchFn);
    assert.equal(calls.length, 1);
    // The pending state again, late: the approval stands.
    await deliver(store, { ...pending, event_id: 'evt_a3' }, fetchFn);
    assert.equal(await license(store), 'disabled');
  });

  test(`${name}: a revoked key without an install does not bind one`, async () => {
    const store = open();
    await bought(store, { instance_id: null });
    await deliver(
      store,
      adjustment('evt_a1', '2026-12-18T10:00:00Z'),
      paddleApi().fetchFn,
    );
    assert.equal(await license(store, 'activate'), 'disabled');
    assert.equal(await license(store), 'disabled');
    assert.equal((await store.byKey(KEY))?.instance_id, null);
  });

  test(`${name}: partial, credited, warned and refused adjustments change nothing`, async () => {
    const store = open();
    await store.insert(row({ instance_id: 'ins_1' }));
    await deliver(
      store,
      txnEvent({
        items: [{ price: { id: 'pri_m' } }, { price: { id: 'pri_other' } }],
      }),
    );
    const { calls, fetchFn } = paddleApi();
    const harmless = [
      { type: 'partial', items: [{ item_id: 'txnitm_1', type: 'partial' }] },
      // The other line in full: the payment for Plus still stands.
      { type: 'partial', items: [{ item_id: 'txnitm_2', type: 'full' }] },
      { type: 'partial', items: [] },
      { status: 'pending_approval' },
      { status: 'rejected' },
      { action: 'credit' },
      { action: 'credit_reverse' },
      { action: 'chargeback_warning' },
      { action: 'chargeback_warning_reverse' },
      { action: 'chargeback', status: 'pending_approval' },
    ];
    for (const [i, over] of harmless.entries()) {
      const event = adjustment(`evt_h${i}`, '2026-12-18T10:00:00Z', {
        id: `adj_h${i}`,
        ...over,
      });
      assert.equal((await deliver(store, event, fetchFn)).status, 200);
      assert.equal(await license(store), 'active', JSON.stringify(over));
    }
    assert.equal(calls.length, 0);
    // Every line in full is a full refund, whatever its type says.
    const every = {
      type: 'partial',
      items: [
        { item_id: 'txnitm_1', type: 'full' },
        { item_id: 'txnitm_2', type: 'full' },
      ],
    };
    await deliver(
      store,
      adjustment('evt_all', '2026-12-18T11:00:00Z', every),
      fetchFn,
    );
    assert.equal(await license(store), 'disabled');
    assert.equal(calls.length, 1);
  });

  test(`${name}: only a refund of the latest payment revokes`, async () => {
    const store = open();
    await bought(store);
    await deliver(store, renewal());
    // The first payment again, late, and a card change in the same period.
    await deliver(store, { ...txnEvent(), event_id: 'evt_late' });
    await deliver(store, {
      ...renewal({
        id: 'txn_01card',
        origin: 'subscription_payment_method_change',
      }),
      event_id: 'evt_card',
    });
    const { calls, fetchFn } = paddleApi();
    await deliver(store, adjustment('evt_a1', '2027-01-18T10:00:00Z'), fetchFn);
    assert.equal(await license(store), 'active');
    assert.equal(calls.length, 0);
    const latest = { id: 'adj_2', transaction_id: RENEWAL };
    await deliver(
      store,
      adjustment('evt_a2', '2027-01-18T11:00:00Z', latest),
      fetchFn,
    );
    assert.equal(await license(store), 'disabled');
    assert.equal(calls.length, 1);
    // The thanks page still finds the key by its first transaction.
    assert.equal((await keyForTransaction(store, TXN)).status, 200);
  });

  test(`${name}: only a later payment brings a refunded key back`, async () => {
    const store = open();
    await bought(store);
    const { fetchFn } = paddleApi();
    await deliver(store, adjustment('evt_a1', '2026-12-18T10:00:00Z'), fetchFn);
    const period = {
      starts_at: '2026-12-17T11:00:00Z',
      ends_at: '2027-01-17T11:00:00Z',
    };
    for (const [i, event] of [
      subEvent('evt_s1', '2026-12-18T10:01:00Z', {
        status: 'canceled',
        current_billing_period: null,
      }),
      subEvent('evt_s2', '2026-12-18T10:02:00Z', {
        status: 'active',
        current_billing_period: period,
      }),
      { ...txnEvent(), event_id: 'evt_t2' },
      {
        ...txnEvent(),
        event_id: 'evt_t3',
        occurred_at: '2026-12-19T00:00:00Z',
      },
    ].entries()) {
      await deliver(store, event, fetchFn);
      assert.equal(await license(store), 'disabled', `event ${i}`);
    }
    await deliver(store, renewal(), fetchFn);
    assert.equal(await license(store), 'active');
  });

  test(`${name}: a chargeback revokes until Paddle wins the dispute`, async () => {
    const store = open();
    await bought(store);
    const { calls, fetchFn } = paddleApi();
    const chargeback = adjustment('evt_c1', '2026-12-18T10:00:00Z', {
      action: 'chargeback',
      type: 'partial',
      items: [],
    });
    await deliver(store, chargeback, fetchFn);
    assert.equal(await license(store), 'disabled');
    assert.equal(calls.length, 1);
    await deliver(
      store,
      subEvent('evt_s1', '2026-12-18T10:01:00Z', {
        status: 'canceled',
        current_billing_period: null,
      }),
    );
    const won = { id: 'adj_2', action: 'chargeback_reverse' };
    await deliver(
      store,
      adjustment('evt_c2', '2026-12-28T10:00:00Z', won),
      fetchFn,
    );
    // The subscription is gone; the period that was paid for is not.
    assert.equal(await license(store), 'active');
    assert.equal(
      (await store.byKey(KEY))?.expires_at,
      '2027-12-17T00:00:00.000Z',
    );
    await deliver(store, { ...chargeback, event_id: 'evt_c3' }, fetchFn);
    assert.equal(await license(store), 'active');
    assert.equal(calls.length, 1);
    // A second dispute over the same payment.
    const again = { id: 'adj_3', action: 'chargeback' };
    await deliver(
      store,
      adjustment('evt_c4', '2027-01-05T10:00:00Z', again),
      fetchFn,
    );
    assert.equal(await license(store), 'disabled');
    await deliver(
      store,
      adjustment('evt_c5', '2027-01-15T10:00:00Z', {
        ...again,
        status: 'reversed',
      }),
      fetchFn,
    );
    assert.equal(await license(store), 'active');
  });

  test(`${name}: winning a dispute does not undo a refund`, async () => {
    const store = open();
    await bought(store);
    const { fetchFn } = paddleApi();
    await deliver(store, adjustment('evt_a1', '2026-12-18T10:00:00Z'), fetchFn);
    const won = { id: 'adj_2', action: 'chargeback_reverse' };
    await deliver(
      store,
      adjustment('evt_a2', '2026-12-28T10:00:00Z', won),
      fetchFn,
    );
    assert.equal(await license(store), 'disabled');
  });

  test(`${name}: a refund that arrives before its key is not lost`, async () => {
    const store = open();
    const { calls, fetchFn } = paddleApi();
    await deliver(store, adjustment('evt_a1', '2026-12-18T10:00:00Z'), fetchFn);
    assert.equal(calls.length, 0);
    const out = await deliver(store, txnEvent(), fetchFn);
    // No email for a key that is already off.
    assert.deepEqual(out, { status: 200, body: { ok: true } });
    assert.equal(await license(store, 'activate'), 'disabled');
    assert.equal(calls.length, 1);
  });

  test(`${name}: a failed cancel keeps the key off and is retried`, async () => {
    const store = open();
    await bought(store);
    const event = adjustment('evt_a1', '2026-12-18T10:00:00Z');
    const denied = await deliver(
      store,
      event,
      paddleApi(refusal('forbidden', 403)).fetchFn,
    );
    assert.deepEqual(denied, {
      status: 502,
      body: { error: 'unavailable', paddle: 'forbidden' },
    });
    assert.equal(await license(store), 'disabled');
    assert.equal(await store.seen('evt_a1'), false);
    assert.equal((await deliver(store, event)).status, 502);
    for (const code of [
      'subscription_is_canceled_action_invalid',
      'subscription_update_when_canceled',
    ]) {
      const { calls, fetchFn } = paddleApi(refusal(code, 400));
      const retry = { ...event, event_id: `evt_${code}` };
      assert.equal((await deliver(store, retry, fetchFn)).status, 200);
      assert.equal(calls.length, 1);
    }
    const { calls, fetchFn } = paddleApi();
    assert.equal((await deliver(store, event, fetchFn)).status, 200);
    assert.equal(calls.length, 1);
    assert.equal(await store.seen('evt_a1'), true);
    assert.equal(await license(store), 'disabled');
  });

  test(`${name}: another product's refund cancels nothing`, async () => {
    const store = open();
    await bought(store);
    const { calls, fetchFn } = paddleApi();
    for (const [i, subscription_id] of ['sub_other', null].entries()) {
      const out = await deliver(
        store,
        adjustment(`evt_o${i}`, '2026-12-18T10:00:00Z', {
          id: `adj_o${i}`,
          transaction_id: 'txn_other',
          subscription_id,
        }),
        fetchFn,
      );
      assert.equal(out.status, 200);
    }
    assert.equal(calls.length, 0);
    assert.equal(await license(store), 'active');
  });
}

test('a refund waits for migration 0002, also for a key sold before it', async () => {
  const { store, migrate } = sqlite(FIRST);
  await store.insert(row({ instance_id: 'ins_1' }));
  const { calls, fetchFn } = paddleApi();
  const refund = adjustment('evt_a1', '2026-12-18T10:00:00Z');
  // The endpoint answers 500 to a throw, so Paddle sends the refund again.
  await assert.rejects(deliver(store, refund, fetchFn), /no such table/);
  migrate(REFUNDS);
  assert.equal(await license(store), 'active');
  // A card change in the first period is not a newer payment.
  await deliver(store, {
    ...txnEvent({
      id: 'txn_01card',
      origin: 'subscription_payment_method_change',
    }),
    event_id: 'evt_card',
  });
  assert.equal((await deliver(store, refund, fetchFn)).status, 200);
  assert.equal(await license(store), 'disabled');
  assert.equal(calls.length, 1);
  await deliver(store, renewal());
  assert.equal(await license(store), 'active');
});

test('sales, renewals and license checks work before migration 0002', async () => {
  const { store } = sqlite(FIRST);
  const sold = await deliver(store, txnEvent());
  assert.equal(sold.created?.key, KEY);
  assert.equal(await license(store, 'activate'), 'active');
  assert.equal((await deliver(store, renewal())).status, 200);
  const held = await store.byKey(KEY);
  assert.equal(held?.expires_at, '2027-02-17T11:00:00.000Z');
  const out = await handle(
    {},
    noFetch,
    'validate',
    { key: KEY, instance_id: held?.instance_id },
    plusOf(store),
  );
  assert.equal(out.body?.status, 'active');
});
