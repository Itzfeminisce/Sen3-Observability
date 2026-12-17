// The edge: real D1, clock and randomness for the pure Paddle cores.

import type { Plus } from './plus.ts';
import { type D1, d1Store, type PaddleEnv } from './store.ts';
import type { Random } from './webhook.ts';

export type PaddleContextEnv = PaddleEnv & { PLUS_DB?: D1 };

export const random: Random = (bytes) => crypto.getRandomValues(bytes);

export function plusOf(env: PaddleContextEnv): Plus | null {
  if (!env.PLUS_DB) return null;
  return {
    env,
    store: d1Store(env.PLUS_DB),
    random,
    now: () => new Date(),
  };
}

export function reply(
  status: number,
  body: Record<string, unknown> | null,
): Response {
  return new Response(body ? JSON.stringify(body) : null, {
    status,
    headers: {
      'content-type': 'application/json',
      'cache-control': 'no-store',
    },
  });
}
