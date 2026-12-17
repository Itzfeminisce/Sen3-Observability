// The license proxy between Sen3 servers and Creem. Pure over an injected
// fetch so the mapping is tested without a network. It never logs.
// Paddle-sold keys (`S3P-` and 32 base32 characters) are answered from D1.

import { handlePlus, type Plus } from '../_paddle/plus.ts';
import { PLUS_KEY } from '../_paddle/webhook.ts';

export type Env = {
  CREEM_API_KEY?: string;
  CREEM_API_BASE?: string;
  PRODUCT_MONTHLY?: string;
  PRODUCT_SIX_MONTHLY?: string;
  PRODUCT_YEARLY?: string;
};

export type Fetch = (url: string, init: RequestInit) => Promise<Response>;

export type Reply = { status: number; body: Record<string, unknown> | null };

const ACTIONS = ['activate', 'validate', 'deactivate', 'portal'] as const;
type Action = (typeof ACTIONS)[number];

const STATUSES = ['active', 'inactive', 'expired', 'disabled'] as const;
type Status = (typeof STATUSES)[number];

type Answer = {
  status: Status;
  instance_id: string | null;
  expires_at: string | null;
  plan: string | null;
  url?: string;
};

type License = {
  id: string;
  product_id: string;
  status: string;
  expires_at?: string | null;
  instance?: { id: string; status: string } | null;
};

// Each portal lookup stays under the free plan's 50 subrequests.
const PORTAL_BUDGET = 45;
const PAGE_SIZE = 50;
// Creem's public portal sign-in, the fallback when no billing link is found.
const PORTAL_LOGIN = 'https://creem.io/portal/login';

const refuse = (status: number, error: 'invalid_key' | 'key_in_use') => ({
  status,
  body: { error },
});
const outage: Reply = { status: 502, body: null };
const ok = (body: Answer): Reply => ({ status: 200, body });

export function planOf(env: Env, productId: string): string | null {
  if (!productId) return null;
  if (productId === env.PRODUCT_MONTHLY) return 'monthly';
  if (productId === env.PRODUCT_SIX_MONTHLY) return 'six_monthly';
  if (productId === env.PRODUCT_YEARLY) return 'yearly';
  return null;
}

function isoOrNull(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const time = Date.parse(value);
  return Number.isNaN(time) ? null : new Date(time).toISOString();
}

function text(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 && value.length <= 256
    ? value
    : null;
}

/** The proxy's answer for a license Creem returned with a 200. */
export function answerOf(
  env: Env,
  license: License,
  instanceId: string | null,
): Answer | null {
  if (!(STATUSES as readonly string[]).includes(license.status)) return null;
  const instance = license.instance ?? null;
  // A deactivated instance means this install no longer holds the key.
  const status =
    instance?.status === 'deactivated'
      ? 'inactive'
      : (license.status as Status);
  return {
    status,
    instance_id: instance?.id ?? instanceId,
    expires_at: isoOrNull(license.expires_at),
    plan: planOf(env, license.product_id),
  };
}

// Only Creem's own error shape refuses a key; anything else is our config.
function keyRefusal(creemStatus: number, body: unknown): Reply {
  const e = body as { trace_id?: unknown; status?: unknown; message?: unknown };
  if (typeof e?.trace_id !== 'string' || typeof e.status !== 'number') {
    return outage;
  }
  if (creemStatus === 404) return refuse(404, 'invalid_key');
  const said = (Array.isArray(e.message) ? e.message : [e.message])
    .filter((m): m is string => typeof m === 'string')
    .join(' ');
  if (/activation limit/i.test(said)) return refuse(409, 'key_in_use');
  if (/license|key|instance/i.test(said)) return refuse(400, 'invalid_key');
  return outage;
}

/** Creem's refusal of a license call, as the proxy answers it. */
export function refusalOf(
  action: Action,
  creemStatus: number,
  instanceId: string | null,
  body: unknown = null,
): Reply {
  if (creemStatus === 400 || creemStatus === 404) {
    return keyRefusal(creemStatus, body);
  }
  if (action === 'deactivate' && creemStatus === 409) {
    return ok({
      status: 'inactive',
      instance_id: instanceId,
      expires_at: null,
      plan: null,
    });
  }
  if (action !== 'activate' && creemStatus === 410) {
    return ok({
      status: 'expired',
      instance_id: instanceId,
      expires_at: null,
      plan: null,
    });
  }
  return outage;
}

const DEFAULT_API_BASE = 'https://api.creem.io';

async function creem(
  env: Env,
  fetchFn: Fetch,
  method: 'GET' | 'POST',
  path: string,
  body?: Record<string, string>,
): Promise<Response | null> {
  try {
    const base = (env.CREEM_API_BASE || DEFAULT_API_BASE).replace(/\/+$/, '');
    return await fetchFn(`${base}${path}`, {
      method,
      headers: {
        'x-api-key': env.CREEM_API_KEY as string,
        accept: 'application/json',
        ...(body ? { 'content-type': 'application/json' } : {}),
      },
      body: body ? JSON.stringify(body) : undefined,
    });
  } catch {
    return null;
  }
}

async function json(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    return null;
  }
}

function isLicense(value: unknown): value is License {
  const v = value as License | null;
  return (
    typeof v === 'object' &&
    v !== null &&
    typeof v.id === 'string' &&
    typeof v.product_id === 'string' &&
    typeof v.status === 'string'
  );
}

type Budget = { left: number };

// Every item of a paged Creem list; null when a page fails or the budget ends.
async function* walk<T>(
  env: Env,
  fetchFn: Fetch,
  path: string,
  query: Record<string, string>,
  budget: Budget,
): AsyncGenerator<T, boolean> {
  let page: number | null = 1;
  while (page !== null) {
    if (budget.left-- <= 0) return false;
    const q = new URLSearchParams({
      ...query,
      page_number: String(page),
      page_size: String(PAGE_SIZE),
    });
    const response = await creem(env, fetchFn, 'GET', `${path}?${q}`);
    if (!response?.ok) return false;
    const v = (await json(response)) as {
      items?: unknown;
      pagination?: { next_page?: unknown };
    } | null;
    if (!Array.isArray(v?.items)) return false;
    yield* v.items as T[];
    const next = v.pagination?.next_page;
    page = typeof next === 'number' ? next : null;
  }
  return true;
}

function customerIdOf(subscription: { customer?: unknown }): string | null {
  const c = subscription.customer;
  const id = typeof c === 'string' ? c : (c as { id?: unknown } | null)?.id;
  return typeof id === 'string' ? id : null;
}

/** Whether the customer holds the license; undefined when Creem failed. */
async function holds(
  env: Env,
  fetchFn: Fetch,
  customerId: string,
  licenseId: string,
  budget: Budget,
): Promise<boolean | undefined> {
  const path = `/v1/customers/${encodeURIComponent(customerId)}/licenses`;
  const licenses = walk<{ id?: unknown }>(env, fetchFn, path, {}, budget);
  while (true) {
    const next = await licenses.next();
    if (next.done) return next.value ? false : undefined;
    if (next.value.id === licenseId) return true;
  }
}

/** The customer who holds this license; null if none, undefined on failure. */
async function customerOf(
  env: Env,
  fetchFn: Fetch,
  license: License,
): Promise<string | null | undefined> {
  // Creem has no license-to-customer lookup: walk the product's subscribers.
  const budget = { left: PORTAL_BUDGET };
  const seen = new Set<string>();
  const subscriptions = walk<{ customer?: unknown }>(
    env,
    fetchFn,
    '/v1/subscriptions/search',
    { product_id: license.product_id },
    budget,
  );
  while (true) {
    const next = await subscriptions.next();
    if (next.done) return next.value ? null : undefined;
    const id = customerIdOf(next.value);
    if (!id || seen.has(id)) continue;
    seen.add(id);
    const held = await holds(env, fetchFn, id, license.id, budget);
    if (held !== false) return held ? id : undefined;
  }
}

async function portalUrl(
  env: Env,
  fetchFn: Fetch,
  customerId: string,
): Promise<string | null> {
  const response = await creem(env, fetchFn, 'POST', '/v1/customers/billing', {
    customer_id: customerId,
  });
  if (!response?.ok) return null;
  const link = (await json(response)) as {
    customer_portal_link?: unknown;
  } | null;
  return typeof link?.customer_portal_link === 'string'
    ? link.customer_portal_link
    : null;
}

type Input = { key: string; name: string | null; instance: string | null };

function inputOf(action: Action, input: unknown): Input | null {
  const fields = (
    typeof input === 'object' && input !== null ? input : {}
  ) as Record<string, unknown>;
  const key = text(fields.key);
  const name = text(fields.instance_name);
  const instance = text(fields.instance_id);
  if (!key || (action === 'activate' ? !name : !instance)) return null;
  return { key, name, instance };
}

async function withPortal(
  env: Env,
  fetchFn: Fetch,
  license: License,
  answer: Answer,
): Promise<Reply> {
  const customerId = await customerOf(env, fetchFn, license);
  const url =
    typeof customerId === 'string'
      ? await portalUrl(env, fetchFn, customerId)
      : null;
  return ok({ ...answer, url: url ?? PORTAL_LOGIN });
}

function viaPlus(
  plus: Plus | null,
  fetchFn: Fetch,
  action: Action,
  fields: Input,
): Promise<Reply> {
  return plus
    ? handlePlus(plus, fetchFn, action, fields)
    : Promise.resolve(outage);
}

/** One proxy call: the action from the path and the parsed JSON body. */
export async function handle(
  env: Env,
  fetchFn: Fetch,
  action: string,
  input: unknown,
  plus: Plus | null = null,
): Promise<Reply> {
  try {
    return await route(env, fetchFn, action, input, plus);
  } catch {
    return outage;
  }
}

async function route(
  env: Env,
  fetchFn: Fetch,
  action: string,
  input: unknown,
  plus: Plus | null,
): Promise<Reply> {
  if (!(ACTIONS as readonly string[]).includes(action)) {
    return { status: 404, body: null };
  }
  const act = action as Action;
  const fields = inputOf(act, input);
  if (!fields) return refuse(400, 'invalid_key');
  if (PLUS_KEY.test(fields.key)) {
    return viaPlus(plus, fetchFn, act, fields);
  }
  if (!env.CREEM_API_KEY) return outage;

  const response = await creem(
    env,
    fetchFn,
    'POST',
    `/v1/licenses/${act === 'portal' ? 'validate' : act}`,
    act === 'activate'
      ? { key: fields.key, instance_name: fields.name as string }
      : { key: fields.key, instance_id: fields.instance as string },
  );
  if (!response) return outage;
  if (!response.ok) {
    return refusalOf(
      act,
      response.status,
      fields.instance,
      await json(response),
    );
  }

  const license = await json(response);
  if (!isLicense(license)) return outage;
  const answer = answerOf(env, license, fields.instance);
  if (!answer) return outage;
  if (
    act === 'portal' &&
    (license.instance?.id !== fields.instance ||
      license.instance?.status === 'deactivated')
  ) {
    return refuse(400, 'invalid_key');
  }
  return act === 'portal'
    ? withPortal(env, fetchFn, license, answer)
    : ok(answer);
}
