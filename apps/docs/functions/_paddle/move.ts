// Moves a Plus key off a server that can no longer release it: a link mailed
// to the buyer's checkout address frees the key once they confirm. Pure over
// injected stores, clock and randomness. It never logs.

import type { Fetch } from '../_license/proxy.ts';
import { canMail, type Message, mailBuyer, REPLY_TO } from './mail.ts';
import type { MoveStore } from './moves.ts';
import type { Plus } from './plus.ts';
import { isRevoked } from './refund.ts';
import type { Row } from './store.ts';
import { PLUS_KEY, type Random, type Reply } from './webhook.ts';

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;
export const LINK_LIFE_MS = 60 * MINUTE;
/** Between two mails for one key, and how many it gets in a day. */
export const QUIET_MS = 10 * MINUTE;
export const DAY_LIMIT = 5;
/** How long a Sen3 server keeps Plus on past the expiry. */
const GRACE_MS = 7 * DAY;

// Never built from the request, so a forged host cannot receive a token.
const PAGE = 'https://sen3.penv.cloud/move-key/';
const TOKEN = /^[0-9a-f]{64}$/;

const refuse = (
  status: number,
  error: string,
  more: Record<string, unknown> = {},
): Reply => ({ status, body: { error, ...more } });

const hex = (bytes: Uint8Array) =>
  Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');

/** 256 random bits; only its hash is kept. */
const newToken = (random: Random) => hex(random(new Uint8Array(32)));

export async function hashOf(token: string): Promise<string> {
  const bytes = new TextEncoder().encode(token);
  return hex(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)));
}

const before = (now: Date, ms: number) =>
  new Date(now.getTime() - ms).toISOString();

/** Whether the subscription is over, so the key turns Plus on nowhere. */
export function hasEnded(row: Row, now: Date): boolean {
  if (row.status !== 'active') return true;
  return (
    row.expires_at !== null &&
    now.getTime() >= Date.parse(row.expires_at) + GRACE_MS
  );
}

/** Over or refunded: a key that would turn Plus on nowhere is not moved. */
const isDead = async (plus: Plus, row: Row, now: Date): Promise<boolean> =>
  hasEnded(row, now) || (await isRevoked(plus.store, row));

const hintOf = (key: string) => `S3P-••••-${key.slice(-4)}`;

const IGNORE =
  'If you did not ask for this, ignore this email. Your key stays where it is.';

function linkMessage(key: string, token: string): Message {
  const url = `${PAGE}#${token}`;
  const hint = hintOf(key);
  return {
    subject: 'Confirm moving your Sen3 Plus key',
    text: [
      `Someone asked to move your Sen3 Plus key (${hint}) to another server.`,
      '',
      'Open this link and confirm:',
      url,
      '',
      'The link works once, for 1 hour. The server using the key will lose Plus. Its data stays.',
      '',
      IGNORE,
      `Questions? Reply to this email or write to ${REPLY_TO}.`,
    ].join('\n'),
    html: [
      `<p>Someone asked to move your Sen3 Plus key (<code>${hint}</code>) to another server.</p>`,
      `<p><a href="${url}">Open this link and confirm</a></p>`,
      '<p>The link works once, for 1 hour. The server using the key will lose Plus. Its data stays.</p>',
      `<p>${IGNORE}<br>`,
      `Questions? Reply to this email or write to ${REPLY_TO}.</p>`,
    ].join(''),
  };
}

function endedMessage(key: string): Message {
  const hint = hintOf(key);
  const line =
    'The subscription behind it has ended, so moving it would not turn Plus on. To use Plus on the new server, get a new key at https://sen3.penv.cloud/pricing/.';
  return {
    subject: 'Your Sen3 Plus subscription has ended',
    text: [
      `Someone asked to move your Sen3 Plus key (${hint}) to another server.`,
      '',
      line,
      '',
      IGNORE,
      `Questions? Reply to this email or write to ${REPLY_TO}.`,
    ].join('\n'),
    html: [
      `<p>Someone asked to move your Sen3 Plus key (<code>${hint}</code>) to another server.</p>`,
      `<p>${line}</p>`,
      `<p>${IGNORE}<br>`,
      `Questions? Reply to this email or write to ${REPLY_TO}.</p>`,
    ].join(''),
  };
}

/** Seconds until the key may be mailed about again. */
async function waitFor(
  moves: MoveStore,
  key: string,
  now: Date,
): Promise<number> {
  const sends = await moves.sends(key, before(now, DAY));
  if (!sends) return 1;
  const until = Math.max(
    Date.parse(sends.last) + QUIET_MS,
    sends.count >= DAY_LIMIT ? Date.parse(sends.first) + DAY : 0,
  );
  return Math.max(1, Math.ceil((until - now.getTime()) / 1000));
}

/**
 * POST /api/license/move `{key}`: mails the buyer a link that frees the key.
 *
 * Whoever sends the key learns what `activate` would have told them and
 * nothing more: that the subscription has ended goes to the buyer's inbox.
 */
export async function requestMove(
  plus: Plus,
  moves: MoveStore,
  fetchFn: Fetch,
  key: unknown,
): Promise<Reply> {
  if (typeof key !== 'string' || !key || key.length > 256) {
    return refuse(400, 'invalid_key');
  }
  // Creem holds every other key, and no address to confirm with (PADDLE.md).
  if (!PLUS_KEY.test(key)) return refuse(422, 'not_movable');
  if (!canMail(plus.env)) {
    return refuse(503, 'unavailable', { code: 'not_configured' });
  }
  const row = await plus.store.byKey(key);
  if (!row) return refuse(404, 'invalid_key');
  if (row.instance_id === null)
    return { status: 200, body: { status: 'free' } };

  const now = plus.now();
  const token = newToken(plus.random);
  const hash = await hashOf(token);
  const opened = await moves.open(
    {
      token_hash: hash,
      key,
      instance_id: row.instance_id,
      created_at: now.toISOString(),
      expires_at: new Date(now.getTime() + LINK_LIFE_MS).toISOString(),
    },
    before(now, QUIET_MS),
    before(now, DAY),
    DAY_LIMIT,
  );
  if (!opened) {
    return refuse(429, 'wait', { retry_after: await waitFor(moves, key, now) });
  }
  const sent = await mailBuyer(
    plus.env,
    fetchFn,
    row.customer_id,
    (await isDead(plus, row, now))
      ? endedMessage(key)
      : linkMessage(key, token),
    `sen3-move-${hash}`,
  );
  if (!sent.ok) {
    await moves.drop(hash);
    return refuse(502, 'unavailable', { code: sent.code });
  }
  return { status: 200, body: { status: 'sent' } };
}

/** POST /api/license/move/confirm `{token}`: frees the key, once. */
export async function confirmMove(
  plus: Plus,
  moves: MoveStore,
  token: unknown,
): Promise<Reply> {
  const dead = refuse(410, 'link_expired');
  if (typeof token !== 'string' || !TOKEN.test(token)) return dead;
  const now = plus.now();
  const at = now.toISOString();
  const hash = await hashOf(token);
  const move = await moves.live(hash, at);
  if (!move) return dead;
  const row = await plus.store.byKey(move.key);
  if (!row || row.instance_id !== move.instance_id) return dead;
  if (await isDead(plus, row, now)) return refuse(409, 'subscription_ended');
  return (await moves.release(hash, at))
    ? { status: 200, body: { status: 'released' } }
    : dead;
}
