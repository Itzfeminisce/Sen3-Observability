import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync, type SQLInputValue } from 'node:sqlite';
import { test } from 'node:test';
import { type Fetch, handle } from '../_license/proxy.ts';
import { sign } from './signature.ts';
import {
  type D1,
  d1Store,
  memoryStore,
  type PaddleEnv,
  type Store,
} from './store.ts';
import { handleWebhook, type Random } from './webhook.ts';

const SECRET = 'pdl_ntfset_test_fake';
const env: PaddleEnv = {
  PADDLE_ENV: 'sandbox',
  PADDLE_WEBHOOK_SECRET: SECRET,
  PADDLE_PRICE_MONTHLY: 'pri_m',
};
const NOW = new Date('2027-01-17T12:00:00Z');
const FIRST_TXN = 'txn_01aaaaaaaaaaaaaaaaaaaaaaaa';
const RENEWAL_TXN = 'txn_01bbbbbbbbbbbbbbbbbbbbbbbb';
const zeros: Random = (bytes) => bytes.fill(0);
const noFetch: Fetch = async () => {
  throw new Error('no network expected');
};

const migration = (name: string) =>
  readFileSync(new URL(`../../migrations/${name}`, import.meta.url), 'utf8');

/** A real SQLite behind the slice of D1's binding the store uses. */
function sqlite(): { db: DatabaseSync; store: Store } {
  const db = new DatabaseSync(':memory:');
  db.exec(migration('0001_paddle.sql'));
  const statement = (sql: string, values: SQLInputValue[] = []) => ({
    bind: (...next: unknown[]) => statement(sql, next as SQLInputValue[]),
    first: async <T>() => (db.prepare(sql).get(...values) ?? null) as T | null,
    all: async <T>() => ({ results: db.prepare(sql).all(...values) as T[] }),
    run: async () => ({
      meta: { changes: Number(db.prepare(sql).run(...values).changes) },
    }),
  });
  const d1: D1 = { prepare: (sql) => statement(sql) };
  return { db, store: d1Store(d1) };
}

const STORES: Record<string, () => Store> = {
  memory: () => memoryStore(),
  sqlite: () => {
    const { db, store } = sqlite();
    db.exec(migration('0004_past_due.sql'));
    return store;
  },
};

async function deliver(
  store: Store,
  id: string,
  type: string,
  occurredAt: string,
  data: Record<string, unknown>,
) {
  const body = JSON.stringify({
    event_id: id,
    event_type: type,
    occurred_at: occurredAt,
    data,
  });
  const ts = Math.floor(NOW.getTime() / 1000);
  const header = `ts=${ts};h1=${await sign(SECRET, ts, body)}`;
  const out = await handleWebhook(
    env,
    store,
    zeros,
    header,
    body,
    NOW,
    noFetch,
  );
  assert.equal(out.status, 200);
}

const transaction = (id: string, startsAt: string, endsAt: string) => ({
  id,
  subscription_id: 'sub_1',
  customer_id: 'ctm_1',
  status: 'completed',
  billing_period: { starts_at: startsAt, ends_at: endsAt },
  items: [{ price: { id: 'pri_m' } }],
});

/** As Paddle sends it: a failed renewal has already moved the period on. */
const subscription = (status: string) => ({
  id: 'sub_1',
  customer_id: 'ctm_1',
  status,
  current_billing_period:
    status === 'canceled' || status === 'paused'
      ? null
      : {
          starts_at: '2027-01-17T11:00:00Z',
          ends_at: '2027-02-17T11:00:00Z',
        },
  items: [{ price: { id: 'pri_m' } }],
});

const purchase = (store: Store) =>
  deliver(
    store,
    'evt_purchase',
    'transaction.completed',
    '2026-12-17T11:00:00Z',
    transaction(FIRST_TXN, '2026-12-17T11:00:00Z', '2027-01-17T11:00:00Z'),
  );
const renewal = (store: Store) =>
  deliver(
    store,
    'evt_renewal',
    'transaction.completed',
    '2027-01-19T09:00:00Z',
    transaction(RENEWAL_TXN, '2027-01-17T11:00:00Z', '2027-02-17T11:00:00Z'),
  );
const pastDue = (store: Store) =>
  deliver(
    store,
    'evt_past_due',
    'subscription.past_due',
    '2027-01-17T11:00:05Z',
    subscription('past_due'),
  );
const updated = (store: Store, id: string, at: string, status: string) =>
  deliver(store, id, 'subscription.updated', at, subscription(status));

const call = (store: Store, action: string, input: Record<string, unknown>) =>
  handle({}, noFetch, action, input, {
    env,
    store,
    random: zeros,
    now: () => NOW,
  });

/** A key bought and activated, and what a daily validate answers for it. */
async function activated(store: Store) {
  await purchase(store);
  const row = await store.bySubscription('sub_1');
  assert.ok(row);
  const on = await call(store, 'activate', {
    key: row.key,
    instance_name: 'srv',
  });
  assert.equal(on.status, 200);
  const instance_id = on.body?.instance_id;
  return {
    key: row.key,
    activation: on.body,
    validate: async () => {
      const out = await call(store, 'validate', { key: row.key, instance_id });
      assert.equal(out.status, 200);
      return out.body;
    },
  };
}

for (const [name, open] of Object.entries(STORES)) {
  test(`${name}: a failed renewal keeps the key active and says so`, async () => {
    const store = open();
    const { validate, activation } = await activated(store);
    assert.deepEqual(await validate(), activation);
    assert.equal('past_due' in (activation ?? {}), false);
    await pastDue(store);
    assert.deepEqual(await validate(), {
      ...activation,
      expires_at: '2027-02-17T11:00:00.000Z',
      past_due: true,
    });
  });

  test(`${name}: a key moved to a new install still says so`, async () => {
    const store = open();
    const { key, activation } = await activated(store);
    await pastDue(store);
    const off = await call(store, 'deactivate', {
      key,
      instance_id: activation?.instance_id,
    });
    assert.equal(off.body?.status, 'inactive');
    assert.equal(off.body?.past_due, undefined);
    const on = await call(store, 'activate', { key, instance_name: 'b' });
    assert.equal(on.body?.past_due, true);
  });

  test(`${name}: the notice clears once the payment goes through`, async () => {
    const steps = {
      transaction: renewal,
      subscription: (store: Store) =>
        updated(store, 'evt_ok', '2027-01-19T09:00:00Z', 'active'),
    };
    for (const recover of Object.values(steps)) {
      const store = open();
      const { validate } = await activated(store);
      await pastDue(store);
      await recover(store);
      const answer = await validate();
      assert.equal(answer?.status, 'active');
      assert.equal(answer?.past_due, undefined);
      assert.equal(answer?.expires_at, '2027-02-17T11:00:00.000Z');
    }
  });

  test(`${name}: changing the card alone does not clear it`, async () => {
    const store = open();
    const { validate } = await activated(store);
    await pastDue(store);
    await deliver(
      store,
      'evt_card',
      'transaction.completed',
      '2027-01-18T09:00:00Z',
      {
        ...transaction(
          'txn_01cccccccccccccccccccccccc',
          '2027-01-17T11:00:00Z',
          '2027-02-17T11:00:00Z',
        ),
        origin: 'subscription_payment_method_change',
      },
    );
    assert.equal((await validate())?.past_due, true);
    await renewal(store);
    assert.equal((await validate())?.past_due, undefined);
  });

  test(`${name}: a subscription that ends is expired, not past due`, async () => {
    for (const status of ['canceled', 'paused']) {
      const store = open();
      const { validate } = await activated(store);
      await pastDue(store);
      await updated(store, 'evt_end', '2027-02-16T11:00:00Z', status);
      const answer = await validate();
      assert.equal(answer?.status, 'expired');
      assert.equal(answer?.past_due, undefined);
      assert.equal((await store.bySubscription('sub_1'))?.past_due, 0);
    }
  });

  test(`${name}: late and repeated events never bring the notice back`, async () => {
    const store = open();
    const { validate } = await activated(store);
    await pastDue(store);
    await renewal(store);
    // The same delivery again, then another from before the payment.
    await pastDue(store);
    await updated(store, 'evt_late', '2027-01-18T11:00:00Z', 'past_due');
    assert.equal((await validate())?.past_due, undefined);
    // The next renewal fails: a newer event does.
    await updated(store, 'evt_next', '2027-02-17T11:00:05Z', 'past_due');
    assert.equal((await validate())?.past_due, true);
  });

  test(`${name}: a recovery that arrives first wins over the failure`, async () => {
    const store = open();
    const { validate } = await activated(store);
    await updated(store, 'evt_ok', '2027-01-19T09:00:00Z', 'active');
    await pastDue(store);
    assert.equal((await validate())?.past_due, undefined);
  });
}

test('before migration 0004 everything but the notice works', async () => {
  const { db, store } = sqlite();
  const { validate, activation } = await activated(store);
  await pastDue(store);
  assert.deepEqual(await validate(), {
    ...activation,
    expires_at: '2027-02-17T11:00:00.000Z',
  });
  await renewal(store);
  assert.equal((await validate())?.status, 'active');
  await updated(store, 'evt_end', '2027-02-17T11:00:00Z', 'canceled');
  assert.equal((await validate())?.status, 'expired');

  // The keys it holds gain the column, and the next failure shows.
  db.exec(migration('0004_past_due.sql'));
  assert.equal((await validate())?.past_due, undefined);
  await updated(store, 'evt_next', '2027-03-17T11:00:00Z', 'past_due');
  assert.equal((await validate())?.past_due, true);
});
