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
  PADDLE_API_KEY: 'pdl_sdbx_apikey_test_fake',
  PADDLE_WEBHOOK_SECRET: SECRET,
  PADDLE_PRICE_MONTHLY: 'pri_m',
};
const FIRST_TXN = 'txn_01aaaaaaaaaaaaaaaaaaaaaaaa';
const RENEWAL_TXN = 'txn_01bbbbbbbbbbbbbbbbbbbbbbbb';
const zeros: Random = (bytes) => bytes.fill(0);

const BOUGHT = '2026-12-17T11:00:00.000Z';
/** The first renewal, and when its payment is said to have failed. */
const RENEWS = '2027-01-17T11:00:00.000Z';
const FAILED = '2027-01-17T11:00:05.000Z';
const NEXT = '2027-02-17T11:00:00.000Z';
const DAY = 86_400_000;
const after = (at: string, ms: number) =>
  new Date(Date.parse(at) + ms).toISOString();

const migration = (name: string) =>
  readFileSync(new URL(`../../migrations/${name}`, import.meta.url), 'utf8');

/** A real SQLite behind the slice of D1's binding the store uses. */
function sqlite(...migrations: string[]): { db: DatabaseSync; store: Store } {
  const db = new DatabaseSync(':memory:');
  for (const name of migrations) db.exec(migration(name));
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
  sqlite: () =>
    sqlite('0001_paddle.sql', '0002_refunds.sql', '0004_renewals.sql').store,
};

/** As Paddle sends it: a failed renewal has already moved the period on. */
const subscription = (
  status: string,
  period: [string, string] | null = [RENEWS, NEXT],
  scheduled: string | null = null,
) => ({
  id: 'sub_1',
  customer_id: 'ctm_1',
  status,
  current_billing_period:
    period && status !== 'canceled' && status !== 'paused'
      ? { starts_at: period[0], ends_at: period[1] }
      : null,
  scheduled_change: scheduled
    ? { action: scheduled, effective_at: period?.[1], resume_at: null }
    : null,
  items: [{ price: { id: 'pri_m' } }],
});

const transaction = (id: string, startsAt: string, endsAt: string) => ({
  id,
  subscription_id: 'sub_1',
  customer_id: 'ctm_1',
  status: 'completed',
  billing_period: { starts_at: startsAt, ends_at: endsAt },
  items: [{ price: { id: 'pri_m' } }],
});

const card = (year: number, month: number) => ({
  type: 'card',
  card: { last4: '4242', expiry_year: year, expiry_month: month },
});

type Answer = () => Response;
const refusal =
  (status: number, code: string): Answer =>
  () =>
    Response.json({ error: { code, detail: 'never shown' } }, { status });
const down: Answer = () => {
  throw new Error('no route');
};

/** Paddle, the site and one server holding a key, on a clock of its own. */
function world(store: Store) {
  let now = new Date(BOUGHT);
  let events = 0;
  const asked: string[] = [];
  const paddle = {
    subscription: (() =>
      Response.json({ data: subscription('active') })) as Answer,
    cancel: (() => Response.json({ data: subscription('canceled') })) as Answer,
    transactions: (() => Response.json({ data: [] })) as Answer,
  };
  const fetchFn: Fetch = async (url, init) => {
    const { pathname, search } = new URL(url);
    assert.equal(
      new Headers(init.headers).get('authorization'),
      `Bearer ${env.PADDLE_API_KEY}`,
    );
    asked.push(`${init.method} ${pathname}`);
    if (pathname === '/transactions') {
      assert.deepEqual(Object.fromEntries(new URLSearchParams(search)), {
        subscription_id: 'sub_1',
        status: 'completed',
        order_by: 'created_at[DESC]',
        per_page: '1',
      });
      return paddle.transactions();
    }
    if (pathname === '/subscriptions/sub_1/cancel') {
      assert.equal(init.body, '{"effective_from":"immediately"}');
      return paddle.cancel();
    }
    assert.equal(pathname, '/subscriptions/sub_1');
    return paddle.subscription();
  };
  const call = (action: string, input: Record<string, unknown>) =>
    handle({}, fetchFn, action, input, {
      env,
      store,
      random: zeros,
      now: () => now,
    });
  const send = async (type: string, at: string, data: object, id?: string) => {
    if (now < new Date(at)) now = new Date(at);
    const body = JSON.stringify({
      event_id: id ?? `evt_${++events}`,
      event_type: type,
      occurred_at: at,
      data,
    });
    const ts = Math.floor(now.getTime() / 1000);
    const header = `ts=${ts};h1=${await sign(SECRET, ts, body)}`;
    const out = await handleWebhook(
      env,
      store,
      zeros,
      header,
      body,
      now,
      fetchFn,
    );
    assert.equal(out.status, 200);
  };
  const updated = (at: string, data: object) =>
    send('subscription.updated', at, data);
  let held: { key: string; instance_id: unknown } | null = null;
  return {
    paddle,
    call,
    updated,
    /** The calls made to Paddle since the last look. */
    asked: () => asked.splice(0),
    at: (time: string) => {
      now = new Date(time);
    },
    row: () => store.bySubscription('sub_1'),
    held: () => {
      assert.ok(held);
      return held;
    },
    pastDue: (at = FAILED) =>
      send('subscription.past_due', at, subscription('past_due'), 'evt_failed'),
    renewal: (at: string) =>
      send(
        'transaction.completed',
        at,
        transaction(RENEWAL_TXN, RENEWS, NEXT),
        'evt_renewal',
      ),
    send,
    /** Buys a key and activates it. */
    async start() {
      await send(
        'transaction.completed',
        BOUGHT,
        transaction(FIRST_TXN, BOUGHT, RENEWS),
      );
      const row = await store.bySubscription('sub_1');
      assert.ok(row);
      const on = await call('activate', { key: row.key, instance_name: 'srv' });
      assert.equal(on.status, 200);
      held = { key: row.key, instance_id: on.body?.instance_id };
      return on.body;
    },
    /** What the server hears, at `time` if given. */
    async validate(time?: string) {
      if (time) now = new Date(time);
      const out = await call('validate', { ...held });
      assert.equal(out.status, 200);
      return out.body;
    },
  };
}

const CANCEL = 'POST /subscriptions/sub_1/cancel';
const LOOK = 'GET /subscriptions/sub_1';
const CARD = 'GET /transactions';

for (const [name, open] of Object.entries(STORES)) {
  const it = (
    what: string,
    run: (w: ReturnType<typeof world>) => Promise<void>,
  ) => test(`${name}: ${what}`, () => run(world(open())));

  it('a failed renewal keeps the key active and says so', async (w) => {
    const activation = await w.start();
    assert.deepEqual(await w.validate(), activation);
    assert.deepEqual(Object.keys(activation ?? {}), [
      'status',
      'instance_id',
      'expires_at',
      'plan',
    ]);
    await w.pastDue();
    assert.deepEqual(await w.validate(), {
      ...activation,
      expires_at: NEXT,
      past_due: true,
    });
    assert.deepEqual(w.asked(), []);
  });

  it('a key moved to a new install still says so', async (w) => {
    await w.start();
    await w.pastDue();
    const off = await w.call('deactivate', w.held());
    assert.equal(off.body?.status, 'inactive');
    assert.equal(off.body?.past_due, undefined);
    const { key } = w.held();
    const on = await w.call('activate', { key, instance_name: 'b' });
    assert.equal(on.body?.past_due, true);
  });

  it('paid within three days, nothing is lost and the notice clears', async (w) => {
    await w.start();
    await w.pastDue();
    await w.renewal(after(FAILED, 3 * DAY - 1000));
    const answer = await w.validate(after(FAILED, 5 * DAY));
    assert.equal(answer?.status, 'active');
    assert.equal(answer?.past_due, undefined);
    assert.equal(answer?.expires_at, NEXT);
    assert.deepEqual(w.asked(), []);
  });

  it('a recovered subscription clears it too, a new card alone does not', async (w) => {
    await w.start();
    await w.pastDue();
    await w.send('transaction.completed', after(FAILED, DAY), {
      ...transaction('txn_01cccccccccccccccccccccccc', RENEWS, NEXT),
      origin: 'subscription_payment_method_change',
    });
    assert.equal((await w.validate())?.past_due, true);
    await w.updated(after(FAILED, 2 * DAY), subscription('active'));
    assert.equal((await w.validate())?.past_due, undefined);
  });

  it('three days unpaid ends the key and cancels, not a moment before', async (w) => {
    await w.start();
    await w.pastDue();
    w.paddle.subscription = () =>
      Response.json({ data: subscription('past_due') });
    // Another try at the same payment does not move the deadline.
    await w.updated(after(FAILED, 2 * DAY), subscription('past_due'));

    const last = await w.validate(after(FAILED, 3 * DAY - 1));
    assert.equal(last?.status, 'active');
    assert.equal(last?.past_due, true);
    assert.deepEqual(w.asked(), []);

    const ended = await w.validate(after(FAILED, 3 * DAY));
    assert.equal(ended?.status, 'expired');
    assert.equal(ended?.past_due, undefined);
    assert.deepEqual(w.asked(), [LOOK, CANCEL]);

    // Canceled: there is nothing left to ask about.
    assert.equal((await w.validate())?.status, 'expired');
    assert.deepEqual(w.asked(), []);
  });

  it('a cancel that fails never keeps the key on, and is tried again', async (w) => {
    await w.start();
    await w.pastDue();
    w.paddle.subscription = () =>
      Response.json({ data: subscription('past_due') });
    w.at(after(FAILED, 3 * DAY));
    for (const failure of [
      refusal(403, 'forbidden'),
      refusal(500, 'internal_error'),
      down,
    ]) {
      w.paddle.cancel = failure;
      assert.equal((await w.validate())?.status, 'expired');
      assert.deepEqual(w.asked(), [LOOK, CANCEL]);
    }
    w.paddle.cancel = refusal(400, 'subscription_is_canceled_action_invalid');
    assert.equal((await w.validate())?.status, 'expired');
    assert.deepEqual(w.asked(), [LOOK, CANCEL]);
    assert.equal((await w.validate())?.status, 'expired');
    assert.deepEqual(w.asked(), []);
  });

  it('cancels nothing it cannot read first', async (w) => {
    await w.start();
    await w.pastDue();
    w.at(after(FAILED, 3 * DAY));
    for (const failure of [
      refusal(403, 'forbidden'),
      () => new Response('nonsense'),
      () => Response.json({ data: { status: 'new_to_us' } }),
      down,
    ]) {
      w.paddle.subscription = failure;
      assert.equal((await w.validate())?.status, 'expired');
      assert.deepEqual(w.asked(), [LOOK]);
    }
  });

  it('a payment that beats the cancel keeps the key on', async (w) => {
    await w.start();
    await w.pastDue();
    // Paid, and its event is still on the way.
    const answer = await w.validate(after(FAILED, 3 * DAY));
    assert.equal(answer?.status, 'active');
    assert.equal(answer?.past_due, undefined);
    assert.deepEqual(w.asked(), [LOOK]);
    // The late events, in whatever order, change nothing.
    await w.updated(after(FAILED, 2 * DAY), subscription('past_due'));
    assert.deepEqual(await w.validate(), answer);
    await w.renewal(after(FAILED, 3 * DAY - 1000));
    assert.deepEqual(await w.validate(), answer);
    assert.deepEqual(w.asked(), []);
  });

  it('an event after three days unpaid cancels without any server', async (w) => {
    await w.start();
    await w.pastDue();
    w.paddle.subscription = () =>
      Response.json({ data: subscription('past_due') });
    await w.updated(after(FAILED, 3 * DAY - 1), subscription('past_due'));
    assert.deepEqual(w.asked(), []);
    w.paddle.cancel = refusal(403, 'forbidden');
    await w.updated(after(FAILED, 4 * DAY), subscription('past_due'));
    assert.deepEqual(w.asked(), [LOOK, CANCEL]);
    w.paddle.cancel = () => Response.json({ data: subscription('canceled') });
    await w.updated(after(FAILED, 5 * DAY), subscription('past_due'));
    assert.deepEqual(w.asked(), [LOOK, CANCEL]);
    assert.equal((await w.validate())?.status, 'expired');
    assert.deepEqual(w.asked(), []);
  });

  it('a paid renewal may be three days late in reaching us', async (w) => {
    await w.start();
    for (const at of [RENEWS, after(RENEWS, 3 * DAY - 1)]) {
      const late = await w.validate(at);
      assert.equal(late?.status, 'active');
      assert.equal(late?.expires_at, RENEWS);
      assert.equal(late?.past_due, undefined);
    }
    w.asked();
    // Later still, Paddle's word counts and not the missing event.
    const answer = await w.validate(after(RENEWS, 3 * DAY));
    assert.equal(answer?.status, 'active');
    assert.equal(answer?.expires_at, NEXT);
    assert.deepEqual(w.asked(), [LOOK]);
    assert.equal((await w.validate())?.status, 'active');
    assert.deepEqual(w.asked(), []);
  });

  it('a late event turns a key back on that ended without news', async (w) => {
    await w.start();
    w.paddle.subscription = down;
    const ended = await w.validate(after(RENEWS, 3 * DAY));
    assert.equal(ended?.status, 'expired');
    await w.renewal('2027-01-17T11:00:09.000Z');
    const answer = await w.validate();
    assert.equal(answer?.status, 'active');
    assert.equal(answer?.expires_at, NEXT);
  });

  it('a failure we never heard of gets its three days from now on', async (w) => {
    await w.start();
    w.paddle.subscription = () =>
      Response.json({ data: subscription('past_due') });
    const found = after(RENEWS, 3 * DAY);
    const answer = await w.validate(found);
    assert.equal(answer?.status, 'active');
    assert.equal(answer?.past_due, true);
    assert.deepEqual(w.asked(), [LOOK]);
    const last = await w.validate(after(found, 3 * DAY - 1));
    assert.equal(last?.status, 'active');
    assert.equal((await w.validate(after(found, 3 * DAY)))?.status, 'expired');
    assert.deepEqual(w.asked(), [LOOK, CANCEL]);
  });

  it('a canceled subscription ends with its period and nothing extra', async (w) => {
    await w.start();
    const planned = subscription('active', [BOUGHT, RENEWS], 'cancel');
    await w.updated(after(BOUGHT, DAY), planned);
    const last = await w.validate(after(RENEWS, -1));
    assert.equal(last?.status, 'active');
    assert.equal(last?.cancels, true);
    assert.equal(last?.expires_at, RENEWS);
    assert.deepEqual(w.asked(), [], 'its card no longer matters');
    // The event that says it is over has not arrived.
    w.paddle.subscription = down;
    const ended = await w.validate(RENEWS);
    assert.equal(ended?.status, 'expired');
    assert.equal(ended?.cancels, undefined);
    w.paddle.subscription = () =>
      Response.json({ data: subscription('canceled') });
    assert.equal((await w.validate())?.status, 'expired');
    assert.deepEqual(w.asked(), [LOOK, LOOK]);
    assert.equal((await w.validate())?.status, 'expired');
    assert.deepEqual(w.asked(), []);
  });

  it('a cancellation taken back renews as before', async (w) => {
    await w.start();
    await w.updated(
      after(BOUGHT, DAY),
      subscription('active', [BOUGHT, RENEWS], 'cancel'),
    );
    await w.updated(
      after(BOUGHT, 2 * DAY),
      subscription('active', [BOUGHT, RENEWS]),
    );
    const answer = await w.validate(RENEWS);
    assert.equal(answer?.status, 'active');
    assert.equal(answer?.cancels, undefined);
  });

  it('a subscription that ends is expired, not past due', async (w) => {
    await w.start();
    await w.pastDue();
    await w.updated(after(FAILED, DAY), subscription('canceled'));
    const answer = await w.validate();
    assert.equal(answer?.status, 'expired');
    assert.equal(answer?.past_due, undefined);
    assert.equal((await w.row())?.past_due_since, null);
    assert.deepEqual(w.asked(), []);
  });

  it('late and repeated events never bring the notice back', async (w) => {
    await w.start();
    await w.pastDue();
    await w.renewal(after(FAILED, 2 * DAY));
    // The same delivery again, then another from before the payment.
    await w.pastDue();
    await w.updated(after(FAILED, DAY), subscription('past_due'));
    assert.equal((await w.validate())?.past_due, undefined);
    // The next renewal fails, with three days of its own.
    const later = [NEXT, '2027-03-17T11:00:00.000Z'] as [string, string];
    await w.updated(NEXT, subscription('past_due', later));
    assert.equal((await w.validate())?.past_due, true);
    assert.equal((await w.row())?.past_due_since, NEXT);
  });

  it('a recovery that arrives first wins over the failure', async (w) => {
    await w.start();
    await w.updated(after(FAILED, DAY), subscription('active'));
    await w.pastDue();
    assert.equal((await w.validate())?.past_due, undefined);
  });

  it('a card that will have expired is said three days before', async (w) => {
    await w.start();
    w.paddle.transactions = () =>
      Response.json({
        data: [
          {
            payments: [
              { status: 'captured', method_details: card(2026, 12) },
              { status: 'error', method_details: card(2030, 1) },
            ],
          },
        ],
      });
    const before = await w.validate(after(RENEWS, -3 * DAY - 1));
    assert.equal(before?.card_expiring, undefined);
    assert.deepEqual(w.asked(), []);
    const answer = await w.validate(after(RENEWS, -3 * DAY));
    assert.deepEqual(w.asked(), [CARD]);
    assert.equal(answer?.status, 'active');
    assert.equal(answer?.card_expiring, true);
    assert.equal(JSON.stringify(answer).includes('4242'), false);

    // Once the payment itself failed, that is the news.
    await w.pastDue();
    const failed = await w.validate();
    assert.equal(failed?.past_due, true);
    assert.equal(failed?.card_expiring, undefined);
    assert.deepEqual(w.asked(), []);
  });

  it('says nothing of a card that is fine or cannot be read', async (w) => {
    await w.start();
    w.at(after(RENEWS, -DAY));
    const paid = (method_details: unknown) => () =>
      Response.json({
        data: [{ payments: [{ status: 'captured', method_details }] }],
      });
    for (const answer of [
      // The renewal's own month still works.
      paid(card(2027, 1)),
      paid({ type: 'paypal' }),
      paid({ type: 'card', card: null }),
      paid(null),
      () => Response.json({ data: [{ payments: [] }] }),
      () => Response.json({ data: [] }),
      () => new Response('nonsense'),
      refusal(403, 'forbidden'),
      down,
    ]) {
      w.paddle.transactions = answer;
      const said = await w.validate();
      assert.equal(said?.status, 'active');
      assert.equal('card_expiring' in (said ?? {}), false);
      assert.deepEqual(w.asked(), [CARD]);
    }
  });
}

test('a dispute won after the cancel gives the paid period and no more', async () => {
  const w = world(memoryStore());
  await w.start();
  const dispute = (id: string, action: string) => ({
    id,
    action,
    type: 'full',
    status: 'approved',
    transaction_id: FIRST_TXN,
    subscription_id: 'sub_1',
  });
  await w.send(
    'adjustment.created',
    after(BOUGHT, DAY),
    dispute('adj_1', 'chargeback'),
  );
  await w.updated(after(BOUGHT, DAY + 1000), subscription('canceled'));
  await w.send(
    'adjustment.created',
    after(BOUGHT, 9 * DAY),
    dispute('adj_2', 'chargeback_reverse'),
  );
  w.paddle.subscription = down;
  assert.equal((await w.validate(after(RENEWS, -1)))?.status, 'active');
  assert.equal((await w.validate(RENEWS))?.status, 'expired');
});

test("another product's subscription is never asked about", async () => {
  const w = world(memoryStore());
  w.at(after(FAILED, 9 * DAY));
  await w.updated(FAILED, { ...subscription('past_due'), id: 'sub_other' });
  assert.deepEqual(w.asked(), []);
});

test('before migration 0004 everything but the notices works', async () => {
  const { db, store } = sqlite('0001_paddle.sql');
  const w = world(store);
  const activation = await w.start();
  await w.pastDue();
  const unsaid = { ...activation, expires_at: NEXT };
  assert.deepEqual(await w.validate(), unsaid);
  // Paddle's own recovery ends it: here nobody knows since when it is unpaid.
  assert.deepEqual(await w.validate(after(FAILED, 9 * DAY)), unsaid);
  await w.renewal(after(FAILED, 9 * DAY));
  assert.equal((await w.validate())?.status, 'active');
  await w.updated(NEXT, subscription('canceled'));
  assert.equal((await w.validate())?.status, 'expired');

  // The keys it holds gain the columns, and the next failure shows.
  db.exec(migration('0004_renewals.sql'));
  assert.equal((await w.validate())?.past_due, undefined);
  const later = [NEXT, '2027-03-17T11:00:00.000Z'] as [string, string];
  await w.updated(NEXT, subscription('past_due', later));
  assert.equal((await w.validate())?.past_due, true);
});
