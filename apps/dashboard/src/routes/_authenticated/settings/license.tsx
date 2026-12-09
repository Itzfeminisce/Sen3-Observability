import { SettingsHeader } from '@rustrak/ui';
import { noop, useQueryErrorResetBoundary } from '@tanstack/react-query';
import { createFileRoute } from '@tanstack/react-router';
import { licenseQueries } from '@/features/license/api/queries';
import { LicenseView } from '@/features/license/ui/components/license-view';
import { ApiError } from '@/shared/api/query';
import { useTranslations } from '@/shared/i18n/use-translations';
import { LoadFailure } from '@/shared/ui/components/load-failure';
import { PageLoading } from '@/shared/ui/components/page-loading';
import { usePermissions } from '@/shared/ui/hooks/use-permissions';

export const Route = createFileRoute('/_authenticated/settings/license')({
  loader: ({ context: { queryClient } }) => {
    void queryClient.query(licenseQueries.current()).catch(noop);
  },
  pendingComponent: LicenseLoading,
  errorComponent: LicenseError,
  component: LicensePage,
});

function LicensePage() {
  const t = useTranslations('license');
  const { isOwner } = usePermissions();
  return (
    <>
      <title>{t('meta.title')}</title>
      <LicenseView
        title={t('title')}
        subtitle={t('subtitle')}
        canManage={isOwner}
      />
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

function LicenseError({ error, reset }: { error: unknown; reset: () => void }) {
  const t = useTranslations('license');
  const te = useTranslations('errors');
  const queries = useQueryErrorResetBoundary();
  if (!(error instanceof ApiError)) throw error;
  return (
    <>
      <title>{t('meta.title')}</title>
      <SettingsHeader title={t('title')} description={t('subtitle')} />
      <LoadFailure
        error={error.error}
        title={te('main.headline')}
        notFoundOnMissing={false}
        onRetry={() => {
          queries.reset();
          reset();
        }}
      />
    </>
  );
}
