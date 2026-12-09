import { queryOptions } from '@tanstack/react-query';
import { orThrow } from '@/shared/api/query';
import { api } from '@/shared/api/rustrak';

/** The install's license. Instance-wide, so under its own root. */
export const licenseQueries = {
  all: () => ['license'] as const,
  current: () =>
    queryOptions({
      queryKey: [...licenseQueries.all(), 'current'],
      queryFn: ({ signal }) => orThrow(api().license.get({ signal })),
    }),
};
