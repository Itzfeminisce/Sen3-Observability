// Public lookups the checkout and thanks pages make.

import { environmentOf, type PaddleEnv, type Store } from './store.ts';
import type { Reply } from './webhook.ts';

const TXN = /^txn_[a-z0-9]{10,60}$/;

/** The key for a subscription's first transaction, once the webhook wrote it. */
export async function keyForTransaction(
  store: Store,
  txn: string | null,
): Promise<Reply> {
  if (!txn || !TXN.test(txn))
    return { status: 400, body: { error: 'invalid_txn' } };
  const row = await store.byTransaction(txn);
  return row
    ? { status: 200, body: { key: row.key, plan: row.plan } }
    : { status: 404, body: { error: 'not_found' } };
}

/** Paddle.js settings; the client token is public by design. */
export function configOf(env: PaddleEnv): Reply {
  const environment = environmentOf(env);
  if (!environment || !env.PADDLE_CLIENT_TOKEN) {
    return { status: 503, body: { error: 'unavailable' } };
  }
  return {
    status: 200,
    body: {
      environment,
      clientToken: env.PADDLE_CLIENT_TOKEN,
      prices: {
        monthly: env.PADDLE_PRICE_MONTHLY ?? null,
        six_monthly: env.PADDLE_PRICE_SIX_MONTHLY ?? null,
        yearly: env.PADDLE_PRICE_YEARLY ?? null,
      },
    },
  };
}
