import type { LicenseView, RustrakError } from '@rustrak/client';
import { isPaid } from './license';

/** Where asking to move a key here stands, as the panel words it. */
export type MoveStep =
  | { kind: 'sent' }
  /** An email went out not long ago: the next may in this many seconds. */
  | { kind: 'wait'; seconds: number }
  /** Only support can move this key. */
  | { kind: 'support' }
  | { kind: 'failed' };

/** What a request that sent no email means to the owner. */
export function moveFailure(error: RustrakError): MoveStep {
  if (error.kind === 'rate_limited' && error.retryAfter !== undefined) {
    return { kind: 'wait', seconds: error.retryAfter };
  }
  return { kind: error.message === 'not_movable' ? 'support' : 'failed' };
}

/** An email is out there: what is left is to confirm in it. */
export const isEmailed = (step: MoveStep | null) =>
  step?.kind === 'sent' || step?.kind === 'wait';

/** What the plan card says: a key held elsewhere reads as that, not as over. */
export const standing = (
  license: Pick<LicenseView, 'state' | 'key_in_use'>,
): LicenseView['state'] | 'in_use' =>
  license.key_in_use ? 'in_use' : license.state;

/** Whether checking a key that was held elsewhere turned Plus on here. */
export function takeover(
  license: Pick<LicenseView, 'state' | 'offline' | 'key_in_use'>,
): 'on' | 'in_use' | 'failed' {
  // Unreachable, the check left the last answer as it was.
  if (license.offline) return 'failed';
  if (license.key_in_use) return 'in_use';
  return isPaid(license) ? 'on' : 'failed';
}
