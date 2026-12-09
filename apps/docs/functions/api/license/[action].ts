import { type Env, handle } from '../../_license/proxy.ts';

type Context = {
  request: Request;
  env: Env;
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
  const reply = await handle(
    context.env,
    (url, init) => fetch(url, init),
    typeof action === 'string' ? action : '',
    input,
  );
  return new Response(reply.body ? JSON.stringify(reply.body) : null, {
    status: reply.status,
    headers: {
      'content-type': 'application/json',
      'cache-control': 'no-store',
    },
  });
};
