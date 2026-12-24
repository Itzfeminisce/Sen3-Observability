import { mutationOptions } from '@tanstack/react-query';
import { orThrow } from '@/shared/api/query';
import { api } from '@/shared/api/rustrak';
import { licenseQueries } from './queries';

/** Every write changes the license the page and the gates read. */
export const licenseMutations = {
  startTrial: () =>
    mutationOptions({
      mutationFn: () => orThrow(api().license.startTrial()),
      meta: { invalidates: [licenseQueries.all()] },
    }),
  setKey: () =>
    mutationOptions({
      mutationFn: (key: string) =>
        orThrow(api().license.setKey({ body: { key } })),
      meta: { invalidates: [licenseQueries.all()] },
    }),
  removeKey: () =>
    mutationOptions({
      mutationFn: () => orThrow(api().license.removeKey()),
      meta: { invalidates: [licenseQueries.all()] },
    }),
  /** Asks for a key another server holds; none is the key this one has. */
  moveKey: () =>
    mutationOptions({
      mutationFn: (key: string | undefined) =>
        orThrow(api().license.moveKey({ body: { key } })),
    }),
  check: () =>
    mutationOptions({
      mutationFn: () => orThrow(api().license.check()),
      meta: { invalidates: [licenseQueries.all()] },
    }),
  portal: () =>
    mutationOptions({ mutationFn: () => orThrow(api().license.portal()) }),
};
