import { type PaddleContextEnv, random, reply } from '../../_paddle/runtime.ts';
import { d1Store } from '../../_paddle/store.ts';
import { handleWebhook } from '../../_paddle/webhook.ts';

type Context = { request: Request; env: PaddleContextEnv };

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
    );
    return reply(out.status, out.body);
  } catch {
    // A 5xx makes Paddle redeliver the event.
    return reply(500, { error: 'unavailable' });
  }
};
