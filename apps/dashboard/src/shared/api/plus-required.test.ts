import { RustrakClient } from '@rustrak/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { isPlusRequired } from './plus-required';
import { ApiError } from './query';

afterEach(() => vi.unstubAllGlobals());

/** What a gated write answers: the client's own error for that status. */
async function failedWith(status: number, body: unknown) {
  vi.stubGlobal(
    'fetch',
    vi.fn(
      async () =>
        new Response(JSON.stringify(body), {
          status,
          headers: { 'content-type': 'application/json' },
        }),
    ),
  );
  const client = new RustrakClient({ baseUrl: 'http://localhost' });
  const result = await client.license.setKey({
    body: { key: 'S3P-TEST-0000' },
  });
  if (result.success) throw new Error('expected a failure');
  return result.error;
}

describe('isPlusRequired', () => {
  it('is true for a 402 read through the client, bare or wrapped', async () => {
    const error = await failedWith(402, {
      error: 'plus_required',
      feature: 'team',
    });
    expect(isPlusRequired(error)).toBe(true);
    expect(isPlusRequired(new ApiError(error))).toBe(true);
  });

  it.each([400, 403, 409, 422, 500])('is false for a %i', async (status) => {
    const error = await failedWith(status, { error: 'x' });
    expect(isPlusRequired(error)).toBe(false);
    expect(isPlusRequired(new ApiError(error))).toBe(false);
  });

  it('is false for what is not an error from the client', () => {
    expect(isPlusRequired(null)).toBe(false);
    expect(isPlusRequired(new Error('402'))).toBe(false);
  });
});
