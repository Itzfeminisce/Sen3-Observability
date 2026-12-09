import { describe, expect, it } from 'vitest';
import { permissionsFrom } from '@/shared/lib/permissions';

describe('license page access', () => {
  it('lets only the owner manage the plan', () => {
    const base = {
      instance: [],
      all_projects: [],
      projects: [],
      plugins: { everywhere: [], projects: [] },
    };
    expect(permissionsFrom({ ...base, is_owner: true }).isOwner).toBe(true);
    expect(permissionsFrom({ ...base, is_owner: false }).isOwner).toBe(false);
  });
});
