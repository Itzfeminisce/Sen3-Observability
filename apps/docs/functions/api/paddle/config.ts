import { configOf } from '../../_paddle/config.ts';
import { type PaddleContextEnv, reply } from '../../_paddle/runtime.ts';

type Context = { env: PaddleContextEnv };

export const onRequestGet = async (context: Context): Promise<Response> => {
  const out = configOf(context.env);
  return reply(out.status, out.body);
};
