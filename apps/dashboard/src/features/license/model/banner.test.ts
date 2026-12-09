import { describe, expect, it } from 'vitest';
import { bannerFor, isLocked, trialChipDays } from './license';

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
