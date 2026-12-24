import { RustrakClient } from '@rustrak/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { isEmailed, moveFailure, standing, takeover } from './move-key';

afterEach(() => vi.unstubAllGlobals());

/** What the owner is told when the server answers with this. */
async function askAnsweredWith(
  status: number,
  body: unknown,
  headers: Record<string, string> = {},
) {
  const fetch = vi.fn(
    async () =>
      new Response(JSON.stringify(body), {
        status,
        headers: { 'content-type': 'application/json', ...headers },
      }),
  );
  vi.stubGlobal('fetch', fetch);
  const client = new RustrakClient({ baseUrl: 'http://localhost' });
  const result = await client.license.moveKey({
    body: { key: 'S3P-TEST-1111' },
  });
  expect(fetch).toHaveBeenCalledTimes(1);
  return result.success ? result.data : moveFailure(result.error);
}

const appError = (type: string) => ({ error: { type, message: 'words' } });

describe('asking for a key to be moved, through the client', () => {
  it('passes on what a successful request did', async () => {
    expect(await askAnsweredWith(200, { status: 'sent' })).toEqual({
      status: 'sent',
    });
    expect(await askAnsweredWith(200, { status: 'free' })).toEqual({
      status: 'free',
    });
  });

  it('counts down to the next email', async () => {
    expect(
      await askAnsweredWith(429, appError('TooManyRequests'), {
        'retry-after': '540',
      }),
    ).toEqual({ kind: 'wait', seconds: 540 });
  });

  it('sends a key it cannot move to support', async () => {
    expect(await askAnsweredWith(422, { error: 'not_movable' })).toEqual({
      kind: 'support',
    });
  });

  it('calls anything else a failure, once', async () => {
    for (const [status, body] of [
      [422, { error: 'invalid_key' }],
      [429, appError('TooManyRequests')],
      [503, appError('ServiceUnavailable')],
      [409, appError('Conflict')],
    ] as const) {
      expect(await askAnsweredWith(status, body)).toEqual({ kind: 'failed' });
    }
  });
});

it('knows when an email waits to be confirmed', () => {
  expect(isEmailed({ kind: 'sent' })).toBe(true);
  expect(isEmailed({ kind: 'wait', seconds: 60 })).toBe(true);
  expect(isEmailed({ kind: 'failed' })).toBe(false);
  expect(isEmailed(null)).toBe(false);
});

it('does not call a key held elsewhere an ended subscription', () => {
  expect(standing({ state: 'expired', key_in_use: true })).toBe('in_use');
  expect(standing({ state: 'expired', key_in_use: false })).toBe('expired');
});

describe('takeover', () => {
  const now = { state: 'active', offline: false, key_in_use: false } as const;

  it('is on once the key is active here', () => {
    expect(takeover(now)).toBe('on');
  });

  it('waits while another server still holds the key', () => {
    expect(takeover({ ...now, state: 'expired', key_in_use: true })).toBe(
      'in_use',
    );
  });

  it('fails when the check got no answer or the key is over', () => {
    expect(
      takeover({ state: 'expired', key_in_use: true, offline: true }),
    ).toBe('failed');
    expect(takeover({ ...now, state: 'expired' })).toBe('failed');
  });
});
