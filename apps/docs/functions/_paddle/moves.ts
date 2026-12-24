// The mailed links that move a key off a lost server, behind the same kind of
// interface as the key table: D1 in production, memory in tests.

import type { D1, Row } from './store.ts';

export type Move = {
  token_hash: string;
  key: string;
  /** The install that held the key when the link was asked for. */
  instance_id: string;
  created_at: string;
  expires_at: string;
};

export type Sends = { last: string; first: string; count: number };

export type MoveStore = {
  /**
   * Records a link unless the key had one after `quietSince`, or `limit` of
   * them after `daySince`. False when it was refused.
   */
  open(
    move: Move,
    quietSince: string,
    daySince: string,
    limit: number,
  ): Promise<boolean>;
  /** The key's links after `since`; null when there are none. */
  sends(key: string, since: string): Promise<Sends | null>;
  /** Forgets a link that never reached its reader. */
  drop(tokenHash: string): Promise<void>;
  /** A link that is unused and not expired at `at`. */
  live(tokenHash: string, at: string): Promise<Move | null>;
  /**
   * Spends the link and frees the key it names, once. False when the link is
   * spent or expired, or another install holds the key by now.
   */
  release(tokenHash: string, at: string): Promise<boolean>;
};

export function d1Moves(db: D1): MoveStore {
  return {
    async open(move, quietSince, daySince, limit) {
      await db
        .prepare('DELETE FROM plus_moves WHERE created_at <= ?1')
        .bind(daySince)
        .run();
      // One statement, so two requests at once cannot both pass the limits.
      const result = await db
        .prepare(
          `INSERT INTO plus_moves (token_hash, key, instance_id, created_at, expires_at)
           SELECT ?1, ?2, ?3, ?4, ?5
           WHERE NOT EXISTS (SELECT 1 FROM plus_moves WHERE key = ?2 AND created_at > ?6)
             AND (SELECT COUNT(*) FROM plus_moves WHERE key = ?2 AND created_at > ?7) < ?8`,
        )
        .bind(
          move.token_hash,
          move.key,
          move.instance_id,
          move.created_at,
          move.expires_at,
          quietSince,
          daySince,
          limit,
        )
        .run();
      return (result.meta?.changes ?? 0) > 0;
    },
    async sends(key, since) {
      const found = await db
        .prepare(
          'SELECT MAX(created_at) AS last, MIN(created_at) AS first, COUNT(*) AS count FROM plus_moves WHERE key = ?1 AND created_at > ?2',
        )
        .bind(key, since)
        .first<Sends>();
      return found && found.count > 0 ? found : null;
    },
    async drop(tokenHash) {
      await db
        .prepare('DELETE FROM plus_moves WHERE token_hash = ?1')
        .bind(tokenHash)
        .run();
    },
    live: (tokenHash, at) =>
      db
        .prepare(
          'SELECT token_hash, key, instance_id, created_at, expires_at FROM plus_moves WHERE token_hash = ?1 AND used_at IS NULL AND expires_at > ?2',
        )
        .bind(tokenHash, at)
        .first<Move>(),
    async release(tokenHash, at) {
      // The key is freed first, in one statement: only one confirm can match,
      // and instance ids are never issued twice, so a link that got this far
      // is dead even if marking it used below fails.
      const result = await db
        .prepare(
          `UPDATE plus_keys SET instance_id = NULL, updated_at = ?2
           WHERE status = 'active' AND EXISTS (
             SELECT 1 FROM plus_moves m
             WHERE m.token_hash = ?1 AND m.used_at IS NULL AND m.expires_at > ?2
               AND m.key = plus_keys.key AND m.instance_id = plus_keys.instance_id
           )`,
        )
        .bind(tokenHash, at)
        .run();
      if ((result.meta?.changes ?? 0) === 0) return false;
      await db
        .prepare('UPDATE plus_moves SET used_at = ?2 WHERE token_hash = ?1')
        .bind(tokenHash, at)
        .run();
      return true;
    },
  };
}

/** An in-memory store with D1's semantics over the key rows given, for tests. */
export function memoryMoves(
  rows: Row[],
): MoveStore & { moves: (Move & { used_at: string | null })[] } {
  const moves: (Move & { used_at: string | null })[] = [];
  const of = (key: string, since: string) =>
    moves.filter((m) => m.key === key && m.created_at > since);
  const live = (hash: string, at: string) =>
    moves.find(
      (m) => m.token_hash === hash && m.used_at === null && m.expires_at > at,
    ) ?? null;
  return {
    moves,
    async open(move, quietSince, daySince, limit) {
      if (
        of(move.key, quietSince).length > 0 ||
        of(move.key, daySince).length >= limit
      ) {
        return false;
      }
      moves.push({ ...move, used_at: null });
      return true;
    },
    async sends(key, since) {
      const at = of(key, since)
        .map((m) => m.created_at)
        .sort();
      return at.length > 0
        ? { last: at[at.length - 1], first: at[0], count: at.length }
        : null;
    },
    async drop(hash) {
      const i = moves.findIndex((m) => m.token_hash === hash);
      if (i >= 0) moves.splice(i, 1);
    },
    live: async (hash, at) => live(hash, at),
    async release(hash, at) {
      const move = live(hash, at);
      const row = rows.find(
        (r) =>
          r.key === move?.key &&
          r.instance_id === move.instance_id &&
          r.status === 'active',
      );
      if (!move || !row) return false;
      row.instance_id = null;
      row.updated_at = at;
      move.used_at = at;
      return true;
    },
  };
}
