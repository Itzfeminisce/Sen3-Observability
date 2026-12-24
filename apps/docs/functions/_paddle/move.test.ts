import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { test } from 'node:test';
import { type Fetch, handle } from '../_license/proxy.ts';
import { onRequestPost as confirmRoute } from '../api/license/move/confirm.ts';
import { onRequestPost as moveRoute } from '../api/license/move/index.ts';
import {
  confirmMove,
  DAY_LIMIT,
  hashOf,
  LINK_LIFE_MS,
  QUIET_MS,
  requestMove,
} from './move.ts';
import { d1Moves, type MoveStore, memoryMoves } from './moves.ts';
import type { Plus } from './plus.ts';
import {
  type D1,
  d1Store,
  memoryStore,
  type PaddleEnv,
  type Row,
  type Store,
} from './store.ts';

const KEY = `S3P-${'A'.repeat(32)}`;
const EMAIL = 'buyer@example.com';
const OLD = 'ins_old';
const START = Date.parse('2026-12-24T12:00:00Z');
const DAY = 86_400_000;
const env: PaddleEnv = {
  PADDLE_ENV: 'sandbox',
  PADDLE_API_KEY: 'pdl_sdbx_apikey_test_fake',
  RESEND_API_KEY: 're_test_fake',
};

const row = (over: Partial<Row> = {}): Row => ({
  key: KEY,
  subscription_id: 'sub_1',
  customer_id: 'ctm_1',
  transaction_id: 'txn_01aaaaaaaaaaaaaaaaaaaaaaaa',
  price_id: 'pri_y',
  plan: 'yearly',
  status: 'active',
  expires_at: '2027-12-17T00:00:00.000Z',
  instance_id: OLD,
  last_event_at: '2026-12-17T10:00:00.000Z',
  created_at: '2026-12-17T10:00:00.000Z',
  updated_at: '2026-12-17T10:00:00.000Z',
  ...over,
});

/** The slice of D1 the stores use, over a real SQLite. */
function sqlite(...migrations: string[]): { db: DatabaseSync; d1: D1 } {
  const db = new DatabaseSync(':memory:');
  for (const name of migrations) {
    db.exec(
      readFileSync(
        new URL(`../../migrations/${name}`, import.meta.url),
        'utf8',
      ),
    );
  }
  type Value = string | number | null;
  const statement = (sql: string, values: Value[] = []) => ({
    bind: (...next: unknown[]) => statement(sql, next as Value[]),
    first: async <T>() => (db.prepare(sql).get(...values) ?? null) as T | null,
    all: async <T>() => ({ results: db.prepare(sql).all(...values) as T[] }),
    run: async () => ({
      meta: { changes: Number(db.prepare(sql).run(...values).changes) },
    }),
  });
  return { db, d1: { prepare: (sql) => statement(sql) } };
}

type World = {
  plus: Plus;
  store: Store;
  moves: MoveStore;
  clock: { now: number };
  mails: { to: string[]; subject: string; text: string; html: string }[];
  fetch: Fetch;
  /** Makes the next mail service calls answer with this status. */
  failWith: { resend: number | 'throw' | null; paddle: number | null };
  key(): Promise<Row>;
};

async function world(kind: string, over: Partial<Row> = {}): Promise<World> {
  let store: Store;
  let moves: MoveStore;
  if (kind === 'sqlite') {
    const { d1 } = sqlite(
      '0001_paddle.sql',
      '0002_refunds.sql',
      '0003_moves.sql',
      '0004_renewals.sql',
    );
    store = d1Store(d1);
    moves = d1Moves(d1);
    await store.insert(row(over));
    await store.update(KEY, over);
  } else {
    const memory = memoryStore([row(over)]);
    store = memory;
    moves = memoryMoves(memory.rows);
  }
  const clock = { now: START };
  const mails: World['mails'] = [];
  const failWith: World['failWith'] = { resend: null, paddle: null };
  return {
    store,
    moves,
    clock,
    mails,
    failWith,
    plus: {
      env,
      store,
      random: (bytes) => crypto.getRandomValues(bytes),
      now: () => new Date(clock.now),
    },
    fetch: async (url, init) => {
      if (url.startsWith('https://sandbox-api.paddle.com/customers/')) {
        return failWith.paddle
          ? new Response('{}', { status: failWith.paddle })
          : Response.json({ data: { email: EMAIL } });
      }
      assert.equal(url, 'https://api.resend.com/emails');
      if (failWith.resend === 'throw') throw new Error('offline');
      if (failWith.resend) {
        return new Response('{}', { status: failWith.resend });
      }
      mails.push(JSON.parse(String(init.body)));
      return Response.json({ id: 'mail_1' });
    },
    key: async () => (await store.byKey(KEY)) as Row,
  };
}

const ask = (w: World, key: unknown = KEY) =>
  requestMove(w.plus, w.moves, w.fetch, key);
const confirm = (w: World, token: unknown) =>
  confirmMove(w.plus, w.moves, token);
const license = (w: World, action: string, input: Record<string, string>) =>
  handle({}, w.fetch, action, { key: KEY, ...input }, w.plus);

/** The token in the newest mail. */
function mailed(w: World): string {
  const text = w.mails.at(-1)?.text ?? '';
  const found = /https:\/\/sen3\.penv\.cloud\/move-key\/#([0-9a-f]{64})\n/.exec(
    text,
  );
  assert.ok(found, 'the mail carries a link');
  return found[1];
}

const SENT = { status: 200, body: { status: 'sent' } };
const DEAD = { status: 410, body: { error: 'link_expired' } };

for (const kind of ['memory', 'sqlite']) {
  const on = (name: string, run: (w: World) => Promise<void>) =>
    test(`${kind}: ${name}`, async () => run(await world(kind)));

  on(
    'a key moves: asked, mailed, confirmed, activated elsewhere',
    async (w) => {
      assert.deepEqual(await ask(w), SENT);
      assert.equal(w.mails.length, 1);
      assert.deepEqual(w.mails[0].to, [EMAIL]);
      assert.equal((await w.key()).instance_id, OLD, 'asking changes nothing');

      const token = mailed(w);
      assert.deepEqual(await confirm(w, token), {
        status: 200,
        body: { status: 'released' },
      });

      // Until the key is used again the old server keeps its grace: a mistaken
      // confirm does not turn Plus off anywhere.
      const waiting = await license(w, 'validate', { instance_id: OLD });
      assert.equal(waiting.status, 200);
      assert.equal(waiting.body?.status, 'inactive');

      const next = await license(w, 'activate', { instance_name: 'new' });
      assert.equal(next.status, 200);
      assert.equal(next.body?.status, 'active');

      // From then on the old server is refused, which turns Plus off there.
      assert.deepEqual(await license(w, 'validate', { instance_id: OLD }), {
        status: 409,
        body: { error: 'key_in_use' },
      });
      await license(w, 'deactivate', { instance_id: OLD });
      assert.equal((await w.key()).instance_id, next.body?.instance_id);
    },
  );

  on('a link works once and never releases a newer install', async (w) => {
    await ask(w);
    const token = mailed(w);
    assert.equal((await confirm(w, token)).status, 200);
    assert.deepEqual(await confirm(w, token), DEAD);

    const next = await license(w, 'activate', { instance_name: 'new' });
    assert.deepEqual(await confirm(w, token), DEAD);
    assert.equal((await w.key()).instance_id, next.body?.instance_id);
  });

  on('an unused link dies when the key moved on without it', async (w) => {
    await ask(w);
    const token = mailed(w);
    await license(w, 'deactivate', { instance_id: OLD });
    assert.deepEqual(await confirm(w, token), DEAD);
    const next = await license(w, 'activate', { instance_name: 'new' });
    assert.deepEqual(await confirm(w, token), DEAD);
    assert.equal((await w.key()).instance_id, next.body?.instance_id);
  });

  on('of confirms at once, one releases', async (w) => {
    await ask(w);
    const token = mailed(w);
    const all = await Promise.all([1, 2, 3, 4].map(() => confirm(w, token)));
    assert.equal(all.filter((r) => r.status === 200).length, 1);
    assert.equal(all.filter((r) => r.status === 410).length, 3);
    // Past the reads, the store itself lets one through.
    await license(w, 'activate', { instance_name: 'new' });
    w.clock.now += QUIET_MS;
    await ask(w);
    const hash = await hashOf(mailed(w));
    const at = new Date(w.clock.now).toISOString();
    const released = await Promise.all(
      [1, 2, 3].map(() => w.moves.release(hash, at)),
    );
    assert.deepEqual(released.sort(), [false, false, true]);
  });

  on('a link expires after an hour', async (w) => {
    await ask(w);
    const token = mailed(w);
    w.clock.now += LINK_LIFE_MS;
    assert.deepEqual(await confirm(w, token), DEAD);
    const at = new Date(w.clock.now).toISOString();
    assert.equal(await w.moves.release(await hashOf(token), at), false);
    assert.equal((await w.key()).instance_id, OLD);
    w.clock.now -= 1000;
    assert.equal((await confirm(w, token)).status, 200);
  });

  on('a wrong or malformed token frees nothing', async (w) => {
    await ask(w);
    const hash = await hashOf(mailed(w));
    for (const bad of [null, 1, '', 'x', 'f'.repeat(64), hash, [mailed(w)]]) {
      assert.deepEqual(await confirm(w, bad), DEAD);
    }
    assert.equal((await w.key()).instance_id, OLD);
  });

  on('one mail per quiet spell, and a few a day', async (w) => {
    const all = await Promise.all([ask(w), ask(w), ask(w)]);
    assert.equal(all.filter((r) => r.status === 200).length, 1);
    assert.equal(w.mails.length, 1);
    const early = await ask(w);
    assert.equal(early.status, 429);
    assert.deepEqual(early.body, {
      error: 'wait',
      retry_after: QUIET_MS / 1000,
    });

    for (let sent = 1; sent < DAY_LIMIT; sent++) {
      w.clock.now += QUIET_MS;
      assert.deepEqual(await ask(w), SENT);
    }
    w.clock.now += QUIET_MS;
    const capped = await ask(w);
    assert.equal(capped.status, 429);
    assert.equal(
      capped.body?.retry_after,
      (START + DAY - w.clock.now) / 1000,
      'until the first of the day falls out',
    );
    assert.equal(w.mails.length, DAY_LIMIT);
    w.clock.now = START + DAY;
    assert.deepEqual(await ask(w), SENT);
  });

  on('an earlier link still works after another is sent', async (w) => {
    await ask(w);
    const first = mailed(w);
    w.clock.now += QUIET_MS;
    await ask(w);
    const second = mailed(w);
    assert.notEqual(first, second);
    assert.equal((await confirm(w, first)).status, 200);
    assert.deepEqual(await confirm(w, second), DEAD);
  });

  on('a mail that fails is no link and no wait', async (w) => {
    w.failWith.paddle = 403;
    assert.deepEqual(await ask(w), {
      status: 502,
      body: { error: 'unavailable', code: 'paddle_403' },
    });
    w.failWith.paddle = null;
    for (const failure of [500, 'throw'] as const) {
      w.failWith.resend = failure;
      assert.equal((await ask(w)).status, 502);
    }
    w.failWith.resend = null;
    assert.deepEqual(await ask(w), SENT);
    assert.equal(w.mails.length, 1);
  });

  test(`${kind}: an ended subscription is told to the buyer, not the caller`, async () => {
    for (const over of [
      { status: 'expired' as const },
      { expires_at: new Date(START - 3 * DAY).toISOString() },
      { past_due_since: new Date(START - 3 * DAY).toISOString() },
      { expires_at: new Date(START).toISOString(), cancels: 1 },
    ]) {
      const w = await world(kind, over);
      assert.deepEqual(await ask(w), SENT);
      assert.match(w.mails[0].text, /has ended/);
      assert.doesNotMatch(JSON.stringify(w.mails[0]), /move-key|[0-9a-f]{64}/);
      assert.equal((await ask(w)).status, 429, 'and it counts as a mail');
    }
    // Late on a renewal or its payment, Plus is still on: it moves.
    const late = new Date(START - 2 * DAY).toISOString();
    for (const over of [{ expires_at: late }, { past_due_since: late }]) {
      const w = await world(kind, over);
      await ask(w);
      assert.equal((await confirm(w, mailed(w))).status, 200);
    }
  });

  on('a key refunded before the confirm is not moved', async (w) => {
    await ask(w);
    await w.store.adjust({
      adjustment_id: 'adj_1',
      transaction_id: row().transaction_id,
      action: 'refund',
      status: 'approved',
      full_items: null,
      occurred_at: '2026-12-24T12:01:00.000Z',
    });
    assert.equal((await confirm(w, mailed(w))).status, 409);
    assert.equal((await w.key()).instance_id, OLD);
  });

  on('a subscription that ends before the confirm is not moved', async (w) => {
    await ask(w);
    const token = mailed(w);
    await w.store.update(KEY, { status: 'expired' });
    assert.deepEqual(await confirm(w, token), {
      status: 409,
      body: { error: 'subscription_ended' },
    });
    const at = new Date(w.clock.now).toISOString();
    assert.equal(await w.moves.release(await hashOf(token), at), false);
    assert.equal((await w.key()).instance_id, OLD);
  });

  on('unknown, free, foreign and malformed keys send nothing', async (w) => {
    assert.deepEqual(await ask(w, `S3P-${'B'.repeat(32)}`), {
      status: 404,
      body: { error: 'invalid_key' },
    });
    for (const foreign of ['ABCDE-FGHIJ-KLMNO', 'S3P-TEST-0000', `${KEY}A`]) {
      assert.deepEqual(await ask(w, foreign), {
        status: 422,
        body: { error: 'not_movable' },
      });
    }
    for (const bad of [null, {}, '', 7, 'A'.repeat(257)]) {
      assert.deepEqual(await ask(w, bad), {
        status: 400,
        body: { error: 'invalid_key' },
      });
    }
    await license(w, 'deactivate', { instance_id: OLD });
    assert.deepEqual(await ask(w), { status: 200, body: { status: 'free' } });
    assert.equal(w.mails.length, 0);
  });
}

test('only the hash of a token is stored, and no answer carries an address', async () => {
  const { db, d1 } = sqlite('0001_paddle.sql', '0003_moves.sql');
  const w = await world('memory');
  const store = d1Store(d1);
  await store.insert(row());
  const plus = { ...w.plus, store };
  const out = await requestMove(plus, d1Moves(d1), w.fetch, KEY);
  const token = mailed(w);
  const saved = JSON.stringify(db.prepare('SELECT * FROM plus_moves').all());
  assert.ok(saved.includes(await hashOf(token)));
  assert.ok(!saved.includes(token));
  assert.ok(!saved.includes(EMAIL));
  assert.ok(!JSON.stringify(out).includes('@'));
  assert.ok(!w.mails[0].text.includes(KEY), 'the mail shows a hint of the key');
});

test('without the mail services the move says so before reading the key', async () => {
  for (const missing of [
    'RESEND_API_KEY',
    'PADDLE_API_KEY',
    'PADDLE_ENV',
  ] as const) {
    const w = await world('memory');
    const plus = { ...w.plus, env: { ...env, [missing]: undefined } };
    for (const key of [KEY, `S3P-${'B'.repeat(32)}`]) {
      assert.deepEqual(await requestMove(plus, w.moves, w.fetch, key), {
        status: 503,
        body: { error: 'unavailable', code: 'not_configured' },
      });
    }
  }
});

test('before the migration only the move fails', async (t) => {
  const { d1 } = sqlite('0001_paddle.sql');
  const store = d1Store(d1);
  await store.insert(row({ instance_id: null }));
  t.mock.method(globalThis, 'fetch', async () => {
    throw new Error('nothing may be sent');
  });
  const post = (
    route: typeof moveRoute,
    body: unknown,
    more: Record<string, unknown> = { PLUS_DB: d1 },
  ) =>
    route({
      request: new Request('https://sen3.penv.cloud/', {
        method: 'POST',
        body: typeof body === 'string' ? body : JSON.stringify(body),
      }),
      env: { ...env, ...more },
    });

  const plus = { ...(await world('memory')).plus, store };
  const active = await handle(
    {},
    async () => new Response(),
    'activate',
    { key: KEY, instance_name: 'a' },
    plus,
  );
  assert.equal(active.status, 200);

  for (const [route, body] of [
    [moveRoute, { key: KEY }],
    [confirmRoute, { token: 'f'.repeat(64) }],
  ] as const) {
    const out = await post(route, body);
    assert.equal(out.status, 503);
    assert.deepEqual(await out.json(), { error: 'unavailable' });
    assert.equal(out.headers.get('cache-control'), 'no-store');
    assert.equal((await post(route, body, {})).status, 503, 'no database');
  }
  assert.equal((await post(moveRoute, 'not json')).status, 400);

  const valid = await handle(
    {},
    async () => new Response(),
    'validate',
    { key: KEY, instance_id: active.body?.instance_id },
    plus,
  );
  assert.equal(valid.body?.status, 'active');
});
