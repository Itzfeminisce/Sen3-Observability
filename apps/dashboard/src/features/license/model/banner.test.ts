import { describe, expect, it } from 'vitest';
import {
  bannerFor,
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

describe('noticeFor', () => {
  const active = {
    state: 'active',
    offline: false,
    past_due: false,
    trial_ends_at: null,
    grace_ends_at: null,
  } as const;

  it('says nothing about a paid plan', () => {
    expect(noticeFor(active)).toBeNull();
  });

  it('warns of a failed payment on the License page only', () => {
    const license = { ...active, past_due: true };
    expect(noticeFor(license)).toBe('past_due');
    expect(bannerFor(license, now)).toBeNull();
  });

  it('gives way to grace, which says the same with a deadline', () => {
    const license = {
      ...active,
      state: 'grace',
      past_due: true,
      offline: true,
      grace_ends_at: inDays(6),
    } as const;
    expect(noticeFor(license)).toBe('grace');
    expect(bannerFor(license, now)?.kind).toBe('grace');
  });

  it('gives way to offline, when the payment cannot be checked', () => {
    expect(noticeFor({ ...active, offline: true })).toBe('offline');
    expect(noticeFor({ ...active, offline: true, past_due: true })).toBe(
      'offline',
    );
  });
});

describe('lineState', () => {
  it('names no renewal date while the payment is due', () => {
    const here = { state: 'active', key_in_use: false } as const;
    expect(lineState({ ...here, past_due: true })).toBe('grace');
    expect(lineState({ ...here, past_due: false })).toBe('active');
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
