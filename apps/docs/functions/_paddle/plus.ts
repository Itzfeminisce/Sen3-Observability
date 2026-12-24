// License calls for Paddle-sold keys, answered from D1 with the same shapes
// and refusals the Creem path gives. Pure over an injected store and fetch.

import { isRevoked } from './refund.ts';
import { cardNotice, hasEnded, settle } from './renewal.ts';
import {
  API_BASE,
  environmentOf,
  type PaddleEnv,
  type Row,
  type Store,
} from './store.ts';
import type { Random, Reply } from './webhook.ts';

export type Plus = {
  env: PaddleEnv;
  store: Store;
  random: Random;
  now: () => Date;
};

export type PlusAction = 'activate' | 'validate' | 'deactivate' | 'portal';
export type PlusInput = { key: string; instance: string | null };
type Fetch = (url: string, init: RequestInit) => Promise<Response>;

const refuse = (status: number, error: 'invalid_key' | 'key_in_use') => ({
  status,
  body: { error },
});
// `validate` says it as `activate` does, so a server whose key was moved can
// tell that from a bad key.
const refuseForeign = (action: PlusAction) =>
  action === 'validate'
    ? refuse(409, 'key_in_use')
    : refuse(400, 'invalid_key');

function answer(
  row: Row,
  instanceId: string | null,
  bound: boolean,
  now: Date,
) {
  const ended = hasEnded(row, now);
  const live = bound && !ended;
  return {
    status: ended ? 'expired' : bound ? 'active' : 'inactive',
    instance_id: instanceId,
    expires_at: row.expires_at,
    plan: row.plan,
    // Sent only while they hold; a server reads their absence as no.
    ...(live && row.past_due_since ? { past_due: true } : {}),
    ...(live && row.cancels ? { cancels: true } : {}),
  };
}

function newInstance(random: Random): string {
  const bytes = random(new Uint8Array(16));
  return `ins_${Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('')}`;
}

async function portalUrl(
  env: PaddleEnv,
  fetchFn: Fetch,
  row: Row,
): Promise<{ url: string } | { code: string }> {
  const environment = environmentOf(env);
  if (!environment || !env.PADDLE_API_KEY) return { code: 'not_configured' };
  const response = await fetchFn(
    `${API_BASE[environment]}/customers/${encodeURIComponent(row.customer_id)}/portal-sessions`,
    {
      method: 'POST',
      headers: {
        authorization: `Bearer ${env.PADDLE_API_KEY.trim()}`,
        'content-type': 'application/json',
      },
      body: JSON.stringify({ subscription_ids: [row.subscription_id] }),
    },
  );
  if (!response.ok) {
    // Paddle's error code (never its detail) says which setting to fix.
    const failed = (await response.json().catch(() => null)) as {
      error?: { code?: unknown };
    } | null;
    const code = failed?.error?.code;
    return {
      code:
        typeof code === 'string' && /^[a-z_]{1,64}$/.test(code)
          ? code
          : `http_${response.status}`,
    };
  }
  const session = (await response.json().catch(() => null)) as {
    data?: { urls?: { general?: { overview?: unknown } } };
  } | null;
  const url = session?.data?.urls?.general?.overview;
  return typeof url === 'string' && url.startsWith('https://')
    ? { url }
    : { code: 'no_url' };
}

/** `disabled`, which gets no grace in the server, for a refunded key. */
async function revokedAnswer(
  plus: Plus,
  action: PlusAction,
  row: Row,
  input: PlusInput,
): Promise<Reply | null> {
  if (action !== 'activate' && action !== 'validate') return null;
  if (!(await isRevoked(plus.store, row))) return null;
  const body = answer(row, input.instance, true, plus.now());
  return { status: 200, body: { ...body, status: 'disabled' } };
}

/** What a server hears about its key: settled first, with its card's notice. */
async function checked(
  plus: Plus,
  fetchFn: Fetch,
  row: Row,
  instance: string | null,
  bound: boolean,
): Promise<Reply> {
  const now = plus.now();
  const settled = await settle(plus.env, plus.store, fetchFn, row, now);
  const notice = bound ? await cardNotice(plus.env, fetchFn, settled, now) : {};
  return {
    status: 200,
    body: { ...answer(settled, instance, bound, now), ...notice },
  };
}

/** One license call for an `S3P-` key held in D1. */
export async function handlePlus(
  plus: Plus,
  fetchFn: Fetch,
  action: PlusAction,
  input: PlusInput,
): Promise<Reply> {
  const row = await plus.store.byKey(input.key);
  if (!row) return refuse(404, 'invalid_key');
  const now = plus.now();
  const at = now.toISOString();

  const revoked = await revokedAnswer(plus, action, row, input);
  if (revoked) return revoked;

  if (action === 'activate') {
    // One install per key, as Creem's activation limit of one.
    if (row.instance_id !== null) return refuse(409, 'key_in_use');
    const instance = newInstance(plus.random);
    if (!(await plus.store.bind(row.key, instance, at))) {
      return refuse(409, 'key_in_use');
    }
    return checked(plus, fetchFn, row, instance, true);
  }

  // A key bound to another install does not answer for this one.
  if (row.instance_id !== null && row.instance_id !== input.instance) {
    return refuseForeign(action);
  }
  const bound = row.instance_id !== null;

  if (action === 'validate') {
    return checked(plus, fetchFn, row, input.instance, bound);
  }
  if (action === 'deactivate') {
    if (bound) await plus.store.unbind(row.key, input.instance as string, at);
    return { status: 200, body: answer(row, input.instance, false, now) };
  }
  if (!bound) return refuse(400, 'invalid_key');
  const portal = await portalUrl(plus.env, fetchFn, row);
  if ('code' in portal) {
    return { status: 502, body: { error: 'unavailable', paddle: portal.code } };
  }
  return {
    status: 200,
    body: { ...answer(row, input.instance, true, now), url: portal.url },
  };
}
