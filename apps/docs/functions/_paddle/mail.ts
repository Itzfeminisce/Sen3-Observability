// Emails a Plus key to the buyer's checkout address. The address is read from
// Paddle per send and never stored or logged; errors carry a code only.

import type { Fetch } from '../_license/proxy.ts';
import { API_BASE, environmentOf, type PaddleEnv, type Row } from './store.ts';
import { PLUS_KEY, type Reply } from './webhook.ts';

export type MailResult = { ok: true } | { ok: false; code: string };

const TXN = /^txn_[a-z0-9]{10,60}$/;
const DEFAULT_FROM = 'Sen3 <accounts@penv.cloud>';
export const REPLY_TO = 'accounts@penv.cloud';
const BUCKET_MS = 10 * 60 * 1000;

const fail = (code: string): MailResult => ({ ok: false, code });

async function errorCode(res: Response, field: 'paddle' | 'resend') {
  try {
    const body = (await res.json()) as {
      error?: { code?: unknown };
      name?: unknown;
    };
    const code = field === 'paddle' ? body.error?.code : body.name;
    if (typeof code === 'string' && /^[\w.-]{1,64}$/.test(code)) return code;
  } catch {}
  return `${field}_${res.status}`;
}

async function buyerEmail(
  env: PaddleEnv,
  fetchFn: Fetch,
  customerId: string,
): Promise<{ email: string } | { code: string }> {
  const environment = environmentOf(env);
  const token = env.PADDLE_API_KEY?.trim();
  if (!environment || !token) return { code: 'not_configured' };
  let res: Response;
  try {
    res = await fetchFn(
      `${API_BASE[environment]}/customers/${encodeURIComponent(customerId)}`,
      { headers: { authorization: `Bearer ${token}` } },
    );
  } catch {
    return { code: 'paddle_unreachable' };
  }
  if (!res.ok) return { code: await errorCode(res, 'paddle') };
  try {
    const email = ((await res.json()) as { data?: { email?: unknown } }).data
      ?.email;
    if (typeof email === 'string' && email.includes('@')) return { email };
  } catch {}
  return { code: 'no_email' };
}

function content(row: Row) {
  const plan = row.plan ?? 'Plus';
  const text = [
    `Your Sen3 Plus key (${plan}):`,
    '',
    row.key,
    '',
    'Paste it in Sen3 under Settings > System > License, or set the SEN3_LICENSE_KEY environment variable.',
    '',
    'Manage billing from the link on your Paddle receipt.',
    `Questions? Reply to this email or write to ${REPLY_TO}.`,
  ].join('\n');
  const html = [
    '<p>Your Sen3 Plus key ',
    `(${plan}):</p>`,
    `<p><code style="font-size:16px">${row.key}</code></p>`,
    '<p>Paste it in Sen3 under <b>Settings &gt; System &gt; License</b>, or set the <code>SEN3_LICENSE_KEY</code> environment variable.</p>',
    '<p>Manage billing from the link on your Paddle receipt.<br>',
    `Questions? Reply to this email or write to ${REPLY_TO}.</p>`,
  ].join('');
  return { text, html };
}

export type Message = { subject: string; text: string; html: string };

/** Whether a mail can be sent at all: both services are set up. */
export const canMail = (env: PaddleEnv): boolean =>
  Boolean(
    env.RESEND_API_KEY?.trim() &&
      env.PADDLE_API_KEY?.trim() &&
      environmentOf(env),
  );

/** Mails a Paddle customer's checkout address through Resend. */
export async function mailBuyer(
  env: PaddleEnv,
  fetchFn: Fetch,
  customerId: string,
  message: Message,
  idempotencyKey: string,
): Promise<MailResult> {
  const resend = env.RESEND_API_KEY?.trim();
  if (!resend) return fail('not_configured');
  const buyer = await buyerEmail(env, fetchFn, customerId);
  if ('code' in buyer) return fail(buyer.code);
  let res: Response;
  try {
    res = await fetchFn('https://api.resend.com/emails', {
      method: 'POST',
      headers: {
        authorization: `Bearer ${resend}`,
        'content-type': 'application/json',
        'idempotency-key': idempotencyKey,
      },
      body: JSON.stringify({
        from: env.RESEND_FROM?.trim() || DEFAULT_FROM,
        to: [buyer.email],
        reply_to: REPLY_TO,
        ...message,
      }),
    });
  } catch {
    return fail('resend_unreachable');
  }
  return res.ok ? { ok: true } : fail(await errorCode(res, 'resend'));
}

/** Looks up the buyer in Paddle and mails them the key through Resend. */
export function sendKeyEmail(
  env: PaddleEnv,
  fetchFn: Fetch,
  row: Row,
  idempotencyKey = `sen3-key-${row.key}`,
): Promise<MailResult> {
  return mailBuyer(
    env,
    fetchFn,
    row.customer_id,
    { subject: 'Your Sen3 Plus license key', ...content(row) },
    idempotencyKey,
  );
}

/** POST /api/paddle/email: resends to the Paddle address of the txn's customer. */
export async function resendKeyForTransaction(
  env: PaddleEnv,
  store: { byTransaction(id: string): Promise<Row | null> },
  fetchFn: Fetch,
  txn: unknown,
  now: Date,
): Promise<Reply> {
  if (typeof txn !== 'string' || !TXN.test(txn))
    return { status: 400, body: { error: 'invalid_txn' } };
  if (!env.RESEND_API_KEY?.trim())
    return {
      status: 503,
      body: { error: 'unavailable', code: 'not_configured' },
    };
  const row = await store.byTransaction(txn);
  if (!row || !PLUS_KEY.test(row.key))
    return { status: 404, body: { error: 'not_found' } };
  const bucket = Math.floor(now.getTime() / BUCKET_MS);
  const out = await sendKeyEmail(
    env,
    fetchFn,
    row,
    `sen3-key-${row.key}-resend-${bucket}`,
  );
  return out.ok
    ? { status: 200, body: { sent: true } }
    : { status: 502, body: { error: 'send_failed', code: out.code } };
}
