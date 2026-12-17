import { resendKeyForTransaction } from '../../_paddle/mail.ts';
import { type PaddleContextEnv, reply } from '../../_paddle/runtime.ts';
import { d1Store } from '../../_paddle/store.ts';

type Context = { request: Request; env: PaddleContextEnv };

export const onRequestPost = async (context: Context): Promise<Response> => {
  const { env, request } = context;
  if (!env.PLUS_DB) return reply(503, { error: 'unavailable' });
  try {
    const body = (await request.json().catch(() => null)) as {
      txn?: unknown;
    } | null;
    const out = await resendKeyForTransaction(
      env,
      d1Store(env.PLUS_DB),
      fetch,
      body?.txn,
      new Date(),
    );
    return reply(out.status, out.body);
  } catch {
    return reply(502, { error: 'send_failed', code: 'unavailable' });
  }
};
