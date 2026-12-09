import { useMutation } from '@tanstack/react-query';
import { toast } from 'sonner';
import { licenseMutations } from '@/features/license/api/mutations';
import { useTranslations } from '@/shared/i18n/use-translations';

/** Opens the billing portal; a failure is a toast, not a page. */
export function usePortal() {
  const t = useTranslations('license');
  const mutation = useMutation(licenseMutations.portal());
  return {
    isPending: mutation.isPending,
    open: () =>
      mutation.mutate(undefined, {
        onSuccess: ({ url }) => window.open(url, '_blank', 'noopener'),
        onError: () => toast.error(t('toasts.portalFailed')),
      }),
  };
}
