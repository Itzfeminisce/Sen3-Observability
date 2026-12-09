import assert from 'node:assert/strict';
import { test } from 'node:test';
import { type Env, type Fetch, handle, planOf } from './proxy.ts';

const env: Env = {
  CREEM_API_KEY: 'creem_test_fake',
  CREEM_API_BASE: 'https://creem.invalid/',
  PRODUCT_MONTHLY: 'prod_m',
  PRODUCT_SIX_MONTHLY: 'prod_6',
  PRODUCT_YEARLY: 'prod_y',
};
const KEY = 'S3P-TEST-0000';

type Call = { method: string; url: string; body: unknown };

function fake(routes: Record<string, (call: Call) => Response | 'throw'>): {
  fetch: Fetch;
  calls: Call[];
} {
  const calls: Call[] = [];
  const fetchFn: Fetch = async (url, init) => {
    const path = new URL(url).pathname;
    const call = {
      method: String(init.method),
      url,
      body: init.body ? JSON.parse(String(init.body)) : null,
    };
    calls.push(call);
    const route = routes[path];
    if (!route) return new Response(null, { status: 404 });
    const out = route(call);
    if (out === 'throw') throw new Error('offline');
    return out;
  };
  return { fetch: fetchFn, calls };
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status });

const license = (over: Record<string, unknown> = {}) => ({
  id: 'lk_1',
  mode: 'test',
  object: 'license',
  product_id: 'prod_y',
  status: 'active',
  key: KEY,
  activation: 1,
  activation_limit: 1,
  expires_at: '2027-01-01T00:00:00Z',
  created_at: '2026-01-01T00:00:00Z',
  instance: { id: 'ins_1', status: 'active', name: 'srv' },
  ...over,
});

test('plan comes from the product id', () => {
  assert.equal(planOf(env, 'prod_m'), 'monthly');
  assert.equal(planOf(env, 'prod_6'), 'six_monthly');
  assert.equal(planOf(env, 'prod_y'), 'yearly');
  assert.equal(planOf(env, 'prod_other'), null);
});

test('activate sends key and instance name and maps the license', async () => {
  const { fetch, calls } = fake({
    '/v1/licenses/activate': () => json(license()),
  });
  const reply = await handle(env, fetch, 'activate', {
    key: KEY,
    instance_name: 'srv',
  });
  assert.deepEqual(reply, {
    status: 200,
    body: {
      status: 'active',
      instance_id: 'ins_1',
      expires_at: '2027-01-01T00:00:00.000Z',
      plan: 'yearly',
    },
  });
  assert.equal(calls[0].url, 'https://creem.invalid/v1/licenses/activate');
  assert.deepEqual(calls[0].body, { key: KEY, instance_name: 'srv' });
});

const creemError = (status: number, message: string[]) =>
  json({ trace_id: 't', status, error: 'x', message, timestamp: 1 }, status);

test('activation limit in a 400 body is key_in_use', async () => {
  const { fetch } = fake({
    '/v1/licenses/activate': () =>
      creemError(400, ['License activation limit reached']),
  });
  const reply = await handle(env, fetch, 'activate', {
    key: KEY,
    instance_name: 'srv',
  });
  assert.deepEqual(reply, { status: 409, body: { error: 'key_in_use' } });
});

test('a 403 is a bad API key, so 502', async () => {
  const { fetch } = fake({
    '/v1/licenses/activate': () => creemError(403, ['Forbidden']),
  });
  const reply = await handle(env, fetch, 'activate', {
    key: KEY,
    instance_name: 'srv',
  });
  assert.equal(reply.status, 502);
});

test('only Creem-shaped key errors refuse the key', async () => {
  const call = (res: () => Response) =>
    handle(env, fake({ '/v1/licenses/validate': res }).fetch, 'validate', {
      key: KEY,
      instance_id: 'ins_1',
    });
  assert.deepEqual(await call(() => creemError(400, ['Invalid license key'])), {
    status: 400,
    body: { error: 'invalid_key' },
  });
  assert.deepEqual(await call(() => creemError(404, ['License not found'])), {
    status: 404,
    body: { error: 'invalid_key' },
  });
  for (const res of [
    () => json({ status: 400 }, 400),
    () => new Response('<html>', { status: 404 }),
    () => creemError(400, ['product_id must be a string']),
  ]) {
    assert.equal((await call(res)).status, 502);
  }
});

test('a missing key or instance is refused without calling Creem', async () => {
  const { fetch, calls } = fake({});
  assert.deepEqual(await handle(env, fetch, 'validate', { key: KEY }), {
    status: 400,
    body: { error: 'invalid_key' },
  });
  assert.deepEqual(await handle(env, fetch, 'activate', null), {
    status: 400,
    body: { error: 'invalid_key' },
  });
  assert.equal(calls.length, 0);
});

test('Creem outages and a bad API key answer 502', async () => {
  for (const out of [
    () => 'throw' as const,
    () => json({}, 500),
    () => json({}, 401),
    () => json({}, 429),
    () => new Response('not json'),
    () => json(license({ status: 'weird' })),
  ]) {
    const { fetch } = fake({ '/v1/licenses/validate': out });
    const reply = await handle(env, fetch, 'validate', {
      key: KEY,
      instance_id: 'ins_1',
    });
    assert.deepEqual(reply, { status: 502, body: null });
  }
});

test('validate of a deactivated instance is inactive', async () => {
  const { fetch } = fake({
    '/v1/licenses/validate': () =>
      json(license({ instance: { id: 'ins_1', status: 'deactivated' } })),
  });
  const reply = await handle(env, fetch, 'validate', {
    key: KEY,
    instance_id: 'ins_1',
  });
  assert.equal(reply.body?.status, 'inactive');
});

test('a revoked or expired key on validate is expired', async () => {
  const { fetch } = fake({ '/v1/licenses/validate': () => json({}, 410) });
  const reply = await handle(env, fetch, 'validate', {
    key: KEY,
    instance_id: 'ins_1',
  });
  assert.deepEqual(reply, {
    status: 200,
    body: {
      status: 'expired',
      instance_id: 'ins_1',
      expires_at: null,
      plan: null,
    },
  });
});

test('deactivating an already deactivated instance is inactive', async () => {
  const { fetch } = fake({ '/v1/licenses/deactivate': () => json({}, 409) });
  const reply = await handle(env, fetch, 'deactivate', {
    key: KEY,
    instance_id: 'ins_1',
  });
  assert.equal(reply.status, 200);
  assert.equal(reply.body?.status, 'inactive');
});

test('portal finds the customer and returns the billing link', async () => {
  const { fetch, calls } = fake({
    '/v1/licenses/validate': () => json(license()),
    '/v1/subscriptions/search': () =>
      json({
        items: [{ customer: 'cust_a' }, { customer: { id: 'cust_b' } }],
        pagination: { next_page: null },
      }),
    '/v1/customers/cust_a/licenses': () =>
      json({ items: [{ id: 'lk_other' }], pagination: { next_page: null } }),
    '/v1/customers/cust_b/licenses': () =>
      json({ items: [{ id: 'lk_1' }], pagination: { next_page: null } }),
    '/v1/customers/billing': () =>
      json({ customer_portal_link: 'https://portal.invalid/x' }),
  });
  const reply = await handle(env, fetch, 'portal', {
    key: KEY,
    instance_id: 'ins_1',
  });
  assert.equal(reply.status, 200);
  assert.equal(reply.body?.url, 'https://portal.invalid/x');
  assert.equal(reply.body?.status, 'active');
  assert.match(calls[1].url, /product_id=prod_y/);
  assert.deepEqual(calls.at(-1)?.body, { customer_id: 'cust_b' });
});

const LOGIN = 'https://creem.io/portal/login';
const portalInput = { key: KEY, instance_id: 'ins_1' };

test('portal falls back to the sign-in page when no customer is found', async () => {
  const { fetch } = fake({
    '/v1/licenses/validate': () => json(license()),
    '/v1/subscriptions/search': () =>
      json({ items: [], pagination: { next_page: null } }),
  });
  const reply = await handle(env, fetch, 'portal', portalInput);
  assert.equal(reply.status, 200);
  assert.equal(reply.body?.url, LOGIN);
});

test('portal falls back when the walk fails or billing fails', async () => {
  const walkFails = fake({
    '/v1/licenses/validate': () => json(license()),
    '/v1/subscriptions/search': () => json({}, 500),
  });
  assert.equal(
    (await handle(env, walkFails.fetch, 'portal', portalInput)).body?.url,
    LOGIN,
  );
  const billingFails = fake({
    '/v1/licenses/validate': () => json(license()),
    '/v1/subscriptions/search': () =>
      json({ items: [{ customer: 'c' }], pagination: { next_page: null } }),
    '/v1/customers/c/licenses': () =>
      json({ items: [{ id: 'lk_1' }], pagination: { next_page: null } }),
    '/v1/customers/billing': () => json({}, 500),
  });
  assert.equal(
    (await handle(env, billingFails.fetch, 'portal', portalInput)).body?.url,
    LOGIN,
  );
});

test('portal needs the sent instance to be live, with no walk', async () => {
  for (const instance of [
    { id: 'ins_other', status: 'active' },
    { id: 'ins_1', status: 'deactivated' },
    null,
  ]) {
    const { fetch, calls } = fake({
      '/v1/licenses/validate': () => json(license({ instance })),
    });
    const reply = await handle(env, fetch, 'portal', portalInput);
    assert.deepEqual(reply, { status: 400, body: { error: 'invalid_key' } });
    assert.equal(calls.length, 1);
  }
});

test('an unknown action is a bare 404', async () => {
  const { fetch } = fake({});
  assert.deepEqual(await handle(env, fetch, 'refund', { key: KEY }), {
    status: 404,
    body: null,
  });
});

test('missing API key answers 502 without calling out', async () => {
  const { fetch, calls } = fake({});
  const bare: Env = {};
  const reply = await handle(bare, fetch, 'validate', {
    key: KEY,
    instance_id: 'x',
  });
  assert.equal(reply.status, 502);
  assert.equal(calls.length, 0);
});

test('unset CREEM_API_BASE defaults to api.creem.io', async () => {
  const { fetch, calls } = fake({});
  await handle({ CREEM_API_KEY: 'creem_test_fake' }, fetch, 'validate', {
    key: KEY,
    instance_id: 'x',
  });
  assert.equal(new URL(calls[0].url).origin, 'https://api.creem.io');
});

test('a bad body answers 400 and a thrown error answers 502', async () => {
  const { fetch } = fake({});
  assert.equal((await handle(env, fetch, 'validate', null)).status, 400);
  const boom = (async () => {
    throw new Error(KEY);
  }) as Fetch;
  const reply = await handle(env, boom, 'validate', {
    key: KEY,
    instance_id: 'x',
  });
  assert.equal(reply.status, 502);
  assert.ok(!JSON.stringify(reply).includes(KEY));
});
