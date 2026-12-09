import { RustrakClient } from '@rustrak/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { keyRefusal } from './license';

afterEach(() => vi.unstubAllGlobals());

/** What the server answers a refused key with: 422 `{"error":"..."}`. */
async function refusedWith(code: string) {
  vi.stubGlobal(
    'fetch',
    vi.fn(
      async () =>
        new Response(JSON.stringify({ error: code }), {
          status: 422,
          headers: { 'content-type': 'application/json' },
        }),
    ),
  );
  const client = new RustrakClient({ baseUrl: 'http://localhost' });
  return client.license.setKey({ body: { key: 'S3P-TEST-1111' } });
}

describe('key refusal through the client', () => {
  it.each(['invalid_key', 'key_in_use'] as const)(
    'reads %s from a 422 body',
    async (code) => {
      const result = await refusedWith(code);
      expect(result.success).toBe(false);
      if (result.success) return;
      expect(result.error.message).toBe(code);
      expect(keyRefusal(result.error.message)).toBe(code);
    },
  );
});
