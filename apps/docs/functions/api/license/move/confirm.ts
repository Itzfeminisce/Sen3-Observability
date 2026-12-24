import { confirmMove } from '../../../_paddle/move.ts';
import { d1Moves } from '../../../_paddle/moves.ts';
import {
  type PaddleContextEnv,
  plusOf,
  reply,
} from '../../../_paddle/runtime.ts';

type Context = { request: Request; env: PaddleContextEnv };

export const onRequestPost = async (context: Context): Promise<Response> => {
  const { env, request } = context;
  const plus = plusOf(env);
  if (!plus || !env.PLUS_DB) return reply(503, { error: 'unavailable' });
  try {
    const body = (await request.json().catch(() => null)) as {
      token?: unknown;
    } | null;
    const out = await confirmMove(plus, d1Moves(env.PLUS_DB), body?.token);
    return reply(out.status, out.body);
  } catch {
    return reply(503, { error: 'unavailable' });
  }
};
