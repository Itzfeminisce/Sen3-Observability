import { sendKeyEmail } from '../../_paddle/mail.ts';
import { type PaddleContextEnv, random, reply } from '../../_paddle/runtime.ts';
import { d1Store } from '../../_paddle/store.ts';
import { handleWebhook } from '../../_paddle/webhook.ts';

type Context = {
  request: Request;
  env: PaddleContextEnv;
  waitUntil(promise: Promise<unknown>): void;
};

export const onRequestPost = async (context: Context): Promise<Response> => {
  const { env, request } = context;
  if (!env.PLUS_DB) return reply(503, { error: 'unavailable' });
  const rawBody = await request.text();
  try {
    const out = await handleWebhook(
      env,
      d1Store(env.PLUS_DB),
      random,
      request.headers.get('paddle-signature'),
      rawBody,
      new Date(),
      fetch,
    );
    // Mail failures never fail the delivery; the thanks page can resend.
    if (out.created && env.RESEND_API_KEY?.trim()) {
      context.waitUntil(
        sendKeyEmail(env, fetch, out.created).catch(() => null),
      );
    }
    return reply(out.status, out.body);
  } catch {
    // A 5xx makes Paddle redeliver the event.
    return reply(500, { error: 'unavailable' });
  }
};
