// Paddle-Signature verification over the raw body, with WebCrypto.

// Paddle's SDKs reject a signature more than five seconds from now.
export const TOLERANCE_SECONDS = 5;

function hex(bytes: ArrayBuffer): string {
  return Array.from(new Uint8Array(bytes), (b) =>
    b.toString(16).padStart(2, '0'),
  ).join('');
}

function sameText(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

export function parseSignature(
  header: string | null,
): { ts: number; h1: string[] } | null {
  if (!header) return null;
  let ts: number | null = null;
  const h1: string[] = [];
  for (const part of header.split(';')) {
    const at = part.indexOf('=');
    if (at < 0) continue;
    const name = part.slice(0, at).trim();
    const value = part.slice(at + 1).trim();
    if (name === 'ts' && /^\d{1,12}$/.test(value)) ts = Number(value);
    // More than one h1 appears while a secret is being rotated.
    if (name === 'h1' && /^[0-9a-f]{64}$/i.test(value)) {
      h1.push(value.toLowerCase());
    }
  }
  return ts === null || h1.length === 0 ? null : { ts, h1 };
}

export async function sign(
  secret: string,
  ts: number,
  rawBody: string,
): Promise<string> {
  const encoder = new TextEncoder();
  const key = await crypto.subtle.importKey(
    'raw',
    encoder.encode(secret),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign'],
  );
  return hex(
    await crypto.subtle.sign('HMAC', key, encoder.encode(`${ts}:${rawBody}`)),
  );
}

/** True when the header signs this exact body with the secret, recently. */
export async function verifySignature(
  secret: string | undefined,
  header: string | null,
  rawBody: string,
  nowSeconds: number,
): Promise<boolean> {
  if (!secret) return false;
  const parsed = parseSignature(header);
  if (!parsed) return false;
  if (Math.abs(nowSeconds - parsed.ts) > TOLERANCE_SECONDS) return false;
  const expected = await sign(secret, parsed.ts, rawBody);
  let match = false;
  for (const candidate of parsed.h1) {
    if (sameText(candidate, expected)) match = true;
  }
  return match;
}
