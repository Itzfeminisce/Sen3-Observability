import { describe, expect, it } from 'vitest';
import {
  bannerDismissKey,
  canRemoveKey,
  canStartTrial,
  checkedSince,
  countOn,
  daysUntil,
  keyRefusal,
  planUrl,
} from './license';

const now = new Date('2026-12-09T12:00:00Z');

describe('license model', () => {
  it('links a plan to the pricing page', () => {
    expect(planUrl('six_monthly')).toBe(
      'https://sen3.penv.cloud/pricing?plan=six_monthly',
    );
  });

  it('counts days left, rounded up and never negative', () => {
    expect(daysUntil('2026-12-10T00:00:00Z', now)).toBe(1);
    expect(daysUntil('2026-12-01T00:00:00Z', now)).toBe(0);
    expect(daysUntil(null, now)).toBe(0);
  });

  it('says how recently the key was checked', () => {
    expect(checkedSince(null, now)).toBe('never');
    expect(checkedSince('2026-12-09T11:59:30Z', now)).toBe('now');
    expect(checkedSince('2026-12-09T08:00:00Z', now)).toBe('today');
    expect(checkedSince('2026-12-07T08:00:00Z', now)).toBe('ago');
  });

  it('starts a trial only on free, removes only a key typed here', () => {
    expect(canStartTrial({ state: 'free' })).toBe(true);
    expect(canStartTrial({ state: 'trial_ended' })).toBe(false);
    expect(canRemoveKey({ state: 'active', source: 'app' })).toBe(true);
    expect(canRemoveKey({ state: 'active', source: 'server' })).toBe(false);
    expect(canRemoveKey({ state: 'free', source: 'none' })).toBe(false);
  });

  it('counts features that are on', () => {
    expect(countOn({ team: true, roles: false, sso: true })).toBe(2);
  });

  it('reads only the two key refusals', () => {
    expect(keyRefusal('invalid_key')).toBe('invalid_key');
    expect(keyRefusal('key_in_use')).toBe('key_in_use');
    expect(keyRefusal('limit')).toBeNull();
  });
});

describe('bannerDismissKey', () => {
  const license = { trial_ends_at: '2027-01-10', grace_ends_at: '2027-02-01' };

  it('differs by kind and by deadline', () => {
    const trial = bannerDismissKey(license, 'trial');
    expect(trial).not.toBe(bannerDismissKey(license, 'grace'));
    expect(trial).not.toBe(
      bannerDismissKey({ ...license, trial_ends_at: '2027-03-01' }, 'trial'),
    );
  });
});
