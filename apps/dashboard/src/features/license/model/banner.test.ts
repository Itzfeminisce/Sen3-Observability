import { describe, expect, it } from 'vitest';
import {
  bannerFor,
  canEnterKey,
  isLocked,
  lineState,
  noticeFor,
  trialChipDays,
} from './license';

const now = new Date('2026-12-01T12:00:00Z');
const inDays = (n: number) =>
  new Date(now.getTime() + n * 86_400_000).toISOString();

describe('bannerFor', () => {
  it('stays quiet while the trial has more than a week', () => {
    const license = {
      state: 'trial',
      trial_ends_at: inDays(8),
      grace_ends_at: null,
    } as const;
    expect(bannerFor(license, now)).toBeNull();
  });

  it('counts the last week of a trial', () => {
    const license = {
      state: 'trial',
      trial_ends_at: inDays(3),
      grace_ends_at: null,
    } as const;
    expect(bannerFor(license, now)).toEqual({ kind: 'trial', days: 3 });
  });

  it('counts a grace period', () => {
    const license = {
      state: 'grace',
      trial_ends_at: null,
      grace_ends_at: inDays(6),
    } as const;
    expect(bannerFor(license, now)).toEqual({ kind: 'grace', days: 6 });
  });

  it('says nothing on Free or an active plan', () => {
    for (const state of ['free', 'active', 'expired', 'trial_ended'] as const) {
      expect(
        bannerFor({ state, trial_ends_at: null, grace_ends_at: null }, now),
      ).toBeNull();
    }
  });
});

const active = {
  state: 'active',
  source: 'app',
  offline: false,
  key_in_use: false,
  past_due: false,
  cancels: false,
  card_expiring: false,
  renews_at: inDays(20),
  trial_ends_at: null,
  grace_ends_at: null,
} as const;

describe('noticeFor', () => {
  it('says nothing about a paid plan', () => {
    expect(noticeFor(active, now)).toBeNull();
    expect(noticeFor({ ...active, renews_at: null }, now)).toBeNull();
  });

  it('announces a renewal from three days before it', () => {
    const second = 1 / 86_400;
    const at = (n: number) =>
      noticeFor({ ...active, renews_at: inDays(n) }, now);
    expect(at(3 + second)).toBeNull();
    expect(at(3)).toBe('renews');
    expect(at(second)).toBe('renews');
    // Passed, with no word yet of the payment: neither due nor failed.
    expect(at(0)).toBeNull();
    expect(at(-2)).toBeNull();
  });

  it('asks for a new card instead when this one will have expired', () => {
    const license = { ...active, renews_at: inDays(2), card_expiring: true };
    expect(noticeFor(license, now)).toBe('card');
  });

  it('announces no renewal of a canceled plan', () => {
    const license = { ...active, renews_at: inDays(2), cancels: true };
    expect(noticeFor(license, now)).toBeNull();
  });

  it('warns of a failed payment on the License page only', () => {
    const license = { ...active, past_due: true };
    expect(noticeFor(license, now)).toBe('past_due');
    expect(bannerFor(license, now)).toBeNull();
  });

  it('counts down a key released from here, on every page', () => {
    const license = {
      ...active,
      state: 'grace',
      offline: true,
      grace_ends_at: inDays(2),
    } as const;
    expect(noticeFor(license, now)).toBe('grace');
    expect(bannerFor(license, now)?.kind).toBe('grace');
  });

  it('says only that the key cannot be checked while it cannot', () => {
    const offline = { ...active, offline: true, renews_at: inDays(2) };
    expect(noticeFor(offline, now)).toBe('offline');
    expect(noticeFor({ ...offline, past_due: true }, now)).toBe('offline');
    expect(noticeFor({ ...offline, state: 'expired' }, now)).toBe(
      'unreachable',
    );
  });

  it('leaves an ended key and one held elsewhere to the plan card', () => {
    expect(noticeFor({ ...active, state: 'expired' }, now)).toBeNull();
    expect(
      noticeFor(
        { ...active, state: 'expired', offline: true, key_in_use: true },
        now,
      ),
    ).toBeNull();
  });
});

describe('lineState', () => {
  const line = (over: object) => lineState({ ...active, ...over }, now);

  it('names a renewal date only when there is one to come', () => {
    expect(line({})).toBe('active');
    expect(line({ past_due: true })).toBe('past_due');
    expect(line({ cancels: true })).toBe('cancels');
    expect(line({ renews_at: inDays(0) })).toBe('renewing');
    expect(line({ renews_at: inDays(-2), offline: true })).toBe('renewing');
  });

  it('tells a key that is over from one that is elsewhere or unchecked', () => {
    const expired = { state: 'expired' };
    expect(line(expired)).toBe('expired');
    expect(line({ ...expired, source: 'server' })).toBe('expired_server');
    expect(line({ ...expired, key_in_use: true })).toBe('in_use');
    expect(line({ ...expired, offline: true })).toBe('unreachable');
    expect(line({ ...expired, offline: true, key_in_use: true })).toBe(
      'in_use',
    );
  });
});

describe('canEnterKey', () => {
  it('takes a key where there is none or in place of an ended one', () => {
    expect(canEnterKey({ state: 'free', source: 'none' })).toBe(true);
    expect(canEnterKey({ state: 'expired', source: 'app' })).toBe(true);
    expect(canEnterKey({ state: 'active', source: 'app' })).toBe(false);
    expect(canEnterKey({ state: 'expired', source: 'server' })).toBe(false);
  });
});

describe('trialChipDays', () => {
  it('shows the days of a trial only', () => {
    expect(
      trialChipDays({ state: 'trial', trial_ends_at: inDays(20) }, now),
    ).toBe(20);
    expect(
      trialChipDays({ state: 'active', trial_ends_at: null }, now),
    ).toBeNull();
  });
});

describe('isLocked', () => {
  it('waits for the license before locking anything', () => {
    expect(isLocked(undefined, 'team')).toBe(false);
  });

  it('locks what the license does not list as on', () => {
    expect(isLocked({ features: { team: true, roles: false } }, 'team')).toBe(
      false,
    );
    expect(isLocked({ features: { team: true, roles: false } }, 'roles')).toBe(
      true,
    );
    expect(isLocked({ features: {} }, 'sso')).toBe(true);
  });
});
