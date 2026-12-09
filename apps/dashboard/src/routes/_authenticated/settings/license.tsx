import { noop } from '@tanstack/react-query';
import { createFileRoute } from '@tanstack/react-router';
import { licenseQueries } from '@/features/license/api/queries';
import { LicenseView } from '@/features/license/ui/components/license-view';
import { useTranslations } from '@/shared/i18n/use-translations';
import { PageLoading } from '@/shared/ui/components/page-loading';

export const Route = createFileRoute('/_authenticated/settings/license')({
  loader: ({ context: { queryClient } }) => {
    void queryClient.query(licenseQueries.current()).catch(noop);
  },
  pendingComponent: LicenseLoading,
  component: LicensePage,
});

function LicensePage() {
  const t = useTranslations('license');
  return (
    <>
      <title>{t('meta.title')}</title>
      <LicenseView title={t('title')} subtitle={t('subtitle')} />
    </>
  );
}

function LicenseLoading() {
  const t = useTranslations('license');
  return (
    <PageLoading>
      <title>{t('meta.title')}</title>
    </PageLoading>
  );
}
