import { requestMove } from '../../../_paddle/move.ts';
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
      key?: unknown;
    } | null;
    const out = await requestMove(
      plus,
      d1Moves(env.PLUS_DB),
      (url, init) => fetch(url, init),
      body?.key,
    );
    return reply(out.status, out.body);
  } catch {
    // Also while migrations/0003_moves.sql has not been run.
    return reply(503, { error: 'unavailable' });
  }
};
