import { type Env, handle, type Reply } from '../../_license/proxy.ts';
import { plusOf } from '../../_paddle/runtime.ts';
import type { D1, PaddleEnv } from '../../_paddle/store.ts';

type Context = {
  request: Request;
  env: Env & PaddleEnv & { PLUS_DB?: D1 };
  params: Record<string, string | string[]>;
};

export const onRequestPost = async (context: Context): Promise<Response> => {
  const action = context.params.action;
  let input: unknown = null;
  try {
    input = await context.request.json();
  } catch {
    input = null;
  }
  let reply: Reply;
  try {
    reply = await handle(
      context.env,
      (url, init) => fetch(url, init),
      typeof action === 'string' ? action : '',
      input,
      plusOf(context.env),
    );
  } catch {
    reply = { status: 502, body: null };
  }
  const body =
    reply.body ?? (reply.status >= 500 ? { error: 'unavailable' } : null);
  return new Response(body ? JSON.stringify(body) : null, {
    status: reply.status,
    headers: {
      'content-type': 'application/json',
      'cache-control': 'no-store',
    },
  });
};
