// What a refund or chargeback does to a Plus key: whether it is revoked, and
// the Paddle call that stops the subscription from billing again.

import type { Fetch } from '../_license/proxy.ts';
import {
  type Adjustment,
  API_BASE,
  environmentOf,
  type PaddleEnv,
  type Row,
  type Store,
} from './store.ts';

/** Whether these adjustments take back a whole payment of `items` lines. */
export function takesBack(adjustments: Adjustment[], items: number): boolean {
  const approved = adjustments.filter((a) => a.status === 'approved');
  return approved.some((a) => {
    // Refunding every line in full is a full refund whose type is `partial`.
    if (a.action === 'refund')
      return a.full_items === null || a.full_items >= items;
    // A payment can be disputed again after Paddle won an earlier dispute.
    return (
      a.action === 'chargeback' &&
      !approved.some(
        (r) =>
          r.action === 'chargeback_reverse' && r.occurred_at > a.occurred_at,
      )
    );
  });
}

export const latestPayment = (row: Row): string =>
  row.latest_transaction_id ?? row.transaction_id;

/**
 * Derived on every read rather than kept as a flag, so no later or repeated
 * event can switch a refunded key back on; a newer payment does.
 */
export async function isRevoked(store: Store, row: Row): Promise<boolean> {
  return takesBack(
    await store.adjustments(latestPayment(row)),
    row.latest_items ?? 1,
  );
}

const ALREADY_CANCELED = new Set([
  'subscription_is_canceled_action_invalid',
  'subscription_update_when_canceled',
]);

/** Cancels at once; null when it is canceled, else a code saying why not. */
export async function cancelSubscription(
  env: PaddleEnv,
  fetchFn: Fetch,
  subscriptionId: string,
): Promise<string | null> {
  const environment = environmentOf(env);
  const token = env.PADDLE_API_KEY?.trim();
  if (!environment || !token) return 'not_configured';
  let response: Response;
  try {
    response = await fetchFn(
      `${API_BASE[environment]}/subscriptions/${encodeURIComponent(subscriptionId)}/cancel`,
      {
        method: 'POST',
        headers: {
          authorization: `Bearer ${token}`,
          'content-type': 'application/json',
        },
        body: JSON.stringify({ effective_from: 'immediately' }),
      },
    );
  } catch {
    return 'paddle_unreachable';
  }
  if (response.ok) return null;
  const failed = (await response.json().catch(() => null)) as {
    error?: { code?: unknown };
  } | null;
  const code = failed?.error?.code;
  if (typeof code !== 'string' || !/^[a-z_]{1,64}$/.test(code)) {
    return `http_${response.status}`;
  }
  return ALREADY_CANCELED.has(code) ? null : code;
}
