import { keyForTransaction } from '../../_paddle/config.ts';
import { type PaddleContextEnv, reply } from '../../_paddle/runtime.ts';
import { d1Store } from '../../_paddle/store.ts';

type Context = { request: Request; env: PaddleContextEnv };

export const onRequestGet = async (context: Context): Promise<Response> => {
  const { env, request } = context;
  if (!env.PLUS_DB) return reply(503, { error: 'unavailable' });
  try {
    const out = await keyForTransaction(
      d1Store(env.PLUS_DB),
      new URL(request.url).searchParams.get('txn'),
    );
    return reply(out.status, out.body);
  } catch {
    return reply(502, { error: 'unavailable' });
  }
};
