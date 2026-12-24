// The Plus key table behind a small interface, so the cores are tested with
// an in-memory store and run against D1 in production.

export type PaddleEnv = {
  PADDLE_ENV?: string;
  PADDLE_API_KEY?: string;
  PADDLE_CLIENT_TOKEN?: string;
  PADDLE_WEBHOOK_SECRET?: string;
  PADDLE_PRICE_MONTHLY?: string;
  PADDLE_PRICE_SIX_MONTHLY?: string;
  PADDLE_PRICE_YEARLY?: string;
  RESEND_API_KEY?: string;
  RESEND_FROM?: string;
};

export type KeyStatus = 'active' | 'expired';

export type Row = {
  key: string;
  subscription_id: string;
  customer_id: string;
  transaction_id: string;
  price_id: string | null;
  plan: string | null;
  status: KeyStatus;
  expires_at: string | null;
  instance_id: string | null;
  last_event_at: string;
  created_at: string;
  updated_at: string;
  /** 1 while a renewal payment is failing; absent until migration 0004 runs. */
  past_due?: number;
};

export type Patch = Partial<
  Pick<
    Row,
    | 'customer_id'
    | 'price_id'
    | 'plan'
    | 'status'
    | 'expires_at'
    | 'last_event_at'
    | 'updated_at'
    | 'past_due'
  >
>;

export type Store = {
  byKey(key: string): Promise<Row | null>;
  bySubscription(id: string): Promise<Row | null>;
  byTransaction(id: string): Promise<Row | null>;
  insert(row: Row): Promise<void>;
  update(key: string, patch: Patch): Promise<void>;
  /** Binds an instance only while the key holds none; false when it does. */
  bind(key: string, instance: string, at: string): Promise<boolean>;
  unbind(key: string, instance: string, at: string): Promise<void>;
  seen(eventId: string): Promise<boolean>;
  remember(eventId: string): Promise<void>;
};

export const API_BASE = {
  sandbox: 'https://sandbox-api.paddle.com',
  production: 'https://api.paddle.com',
} as const;

export function environmentOf(env: PaddleEnv): 'sandbox' | 'production' | null {
  return env.PADDLE_ENV === 'sandbox' || env.PADDLE_ENV === 'production'
    ? env.PADDLE_ENV
    : null;
}

export function planOfPrice(env: PaddleEnv, priceId: unknown): string | null {
  if (typeof priceId !== 'string' || !priceId) return null;
  if (priceId === env.PADDLE_PRICE_MONTHLY) return 'monthly';
  if (priceId === env.PADDLE_PRICE_SIX_MONTHLY) return 'six_monthly';
  if (priceId === env.PADDLE_PRICE_YEARLY) return 'yearly';
  return null;
}

type D1Statement = {
  bind(...values: unknown[]): D1Statement;
  first<T = Record<string, unknown>>(): Promise<T | null>;
  run(): Promise<{ meta?: { changes?: number } }>;
};

/** The slice of Cloudflare's D1Database binding this module uses. */
export type D1 = { prepare(sql: string): D1Statement };

const COLUMNS = [
  'key',
  'subscription_id',
  'customer_id',
  'transaction_id',
  'price_id',
  'plan',
  'status',
  'expires_at',
  'instance_id',
  'last_event_at',
  'created_at',
  'updated_at',
] as const;

const PATCHABLE = new Set<string>([
  'customer_id',
  'price_id',
  'plan',
  'status',
  'expires_at',
  'last_event_at',
  'updated_at',
  'past_due',
]);

export function d1Store(db: D1): Store {
  const one = (column: string, value: string) =>
    db
      .prepare(`SELECT * FROM plus_keys WHERE ${column} = ?1`)
      .bind(value)
      .first<Row>();
  return {
    byKey: (key) => one('key', key),
    bySubscription: (id) => one('subscription_id', id),
    byTransaction: (id) => one('transaction_id', id),
    async insert(row) {
      await db
        .prepare(
          `INSERT INTO plus_keys (${COLUMNS.join(', ')}) VALUES (${COLUMNS.map((_, i) => `?${i + 1}`).join(', ')})`,
        )
        .bind(...COLUMNS.map((c) => row[c]))
        .run();
    },
    async update(key, patch) {
      const entries = Object.entries(patch).filter(
        ([column, value]) => PATCHABLE.has(column) && value !== undefined,
      );
      if (entries.length === 0) return;
      const sets = entries.map(([column], i) => `${column} = ?${i + 2}`);
      await db
        .prepare(`UPDATE plus_keys SET ${sets.join(', ')} WHERE key = ?1`)
        .bind(key, ...entries.map(([, value]) => value))
        .run();
    },
    async bind(key, instance, at) {
      const result = await db
        .prepare(
          'UPDATE plus_keys SET instance_id = ?2, updated_at = ?3 WHERE key = ?1 AND instance_id IS NULL',
        )
        .bind(key, instance, at)
        .run();
      return (result.meta?.changes ?? 0) > 0;
    },
    async unbind(key, instance, at) {
      await db
        .prepare(
          'UPDATE plus_keys SET instance_id = NULL, updated_at = ?3 WHERE key = ?1 AND instance_id = ?2',
        )
        .bind(key, instance, at)
        .run();
    },
    async seen(eventId) {
      const row = await db
        .prepare('SELECT event_id FROM paddle_events WHERE event_id = ?1')
        .bind(eventId)
        .first();
      return row !== null;
    },
    async remember(eventId) {
      await db
        .prepare('INSERT OR IGNORE INTO paddle_events (event_id) VALUES (?1)')
        .bind(eventId)
        .run();
    },
  };
}

/** An in-memory store with D1's semantics, for tests. */
export function memoryStore(rows: Row[] = []): Store & { rows: Row[] } {
  const events = new Set<string>();
  const find = (pred: (row: Row) => boolean) =>
    Promise.resolve(rows.find(pred) ?? null);
  return {
    rows,
    byKey: (key) => find((r) => r.key === key),
    bySubscription: (id) => find((r) => r.subscription_id === id),
    byTransaction: (id) => find((r) => r.transaction_id === id),
    async insert(row) {
      if (
        rows.some(
          (r) =>
            r.key === row.key ||
            r.subscription_id === row.subscription_id ||
            r.transaction_id === row.transaction_id,
        )
      ) {
        throw new Error('UNIQUE constraint failed');
      }
      rows.push({ past_due: 0, ...row });
    },
    async update(key, patch) {
      const row = rows.find((r) => r.key === key);
      if (row) Object.assign(row, patch);
    },
    async bind(key, instance, at) {
      const row = rows.find((r) => r.key === key);
      if (!row || row.instance_id !== null) return false;
      row.instance_id = instance;
      row.updated_at = at;
      return true;
    },
    async unbind(key, instance, at) {
      const row = rows.find((r) => r.key === key);
      if (row && row.instance_id === instance) {
        row.instance_id = null;
        row.updated_at = at;
      }
    },
    seen: async (id) => events.has(id),
    remember: async (id) => {
      events.add(id);
    },
  };
}
