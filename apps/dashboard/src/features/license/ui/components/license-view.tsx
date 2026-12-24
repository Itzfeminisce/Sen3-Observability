import type { LicenseView as License } from '@rustrak/client';
import {
  Button,
  OkIcon,
  RefreshIcon,
  SecurityIcon,
  SettingSection,
  SettingsHeader,
  StarIcon,
  Tag,
  TokensIcon,
  WarningIcon,
} from '@rustrak/ui';
import { useMutation, useQuery, useSuspenseQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { toast } from 'sonner';
import { useFormatter } from 'use-intl';
import { licenseMutations } from '@/features/license/api/mutations';
import { licenseQueries } from '@/features/license/api/queries';
import {
  canRemoveKey,
  canStartTrial,
  checkedSince,
  countOn,
  daysUntil,
  FEATURE_ROWS,
  hasKey,
  isPaid,
} from '@/features/license/model/license';
import { standing } from '@/features/license/model/move-key';
import { PRICING_URL } from '@/shared/config/plus';
import { useNow } from '@/shared/i18n/use-now';
import { useTranslations } from '@/shared/i18n/use-translations';
import { RelativeTime } from '@/shared/ui/components/relative-time';
import { usePortal } from '../hooks/use-portal';
import { KeyDialog, PlanDialog, RemoveKeyDialog } from './license-dialogs';
import { MoveKeyDialog } from './move-key';

type Dialogs = 'key' | 'move' | 'plan' | 'remove' | null;

/** The plan, its key and billing, and what Plus turns on. */
export function LicenseView({
  title,
  subtitle,
  canManage,
}: {
  title: string;
  subtitle: string;
  /** Only the owner changes the plan; the server refuses anyone else. */
  canManage: boolean;
}) {
  const { data: license } = useSuspenseQuery(licenseQueries.current());
  const [dialog, setDialog] = useState<Dialogs>(null);
  const close = (open: boolean) => !open && setDialog(null);

  return (
    <div className="min-w-0">
      <SettingsHeader title={title} description={subtitle} />
      <Banner license={license} canManage={canManage} />
      <PlanCard license={license} onOpen={setDialog} canManage={canManage} />
      <Features license={license} />
      <Footer license={license} />
      {canManage ? (
        <>
          <KeyDialog open={dialog === 'key'} onOpenChange={close} />
          <MoveKeyDialog open={dialog === 'move'} onOpenChange={close} />
          <PlanDialog open={dialog === 'plan'} onOpenChange={close} />
          <RemoveKeyDialog open={dialog === 'remove'} onOpenChange={close} />
        </>
      ) : null}
    </div>
  );
}

/** Payment failed, or the last check could not reach the license service. */
function Banner({
  license,
  canManage,
}: {
  license: License;
  canManage: boolean;
}) {
  const t = useTranslations('license');
  const now = useNow();
  const refetch = useQuery(licenseQueries.current());
  const portal = usePortal();
  const grace = license.state === 'grace';
  if (!grace && !license.offline) return null;
  return (
    <div
      role="alert"
      className="mb-4 flex items-center gap-3 rounded-lg bg-sev-warning-surface px-4 py-3 text-value text-sev-warning-fg"
    >
      <WarningIcon size="sm" aria-hidden="true" />
      <span className="flex-1">
        {grace
          ? t('banner.grace', {
              days: daysUntil(license.grace_ends_at, now),
            })
          : t('banner.offline')}
      </span>
      {grace ? null : (
        <Button
          size="sm"
          icon={RefreshIcon}
          onClick={() => void refetch.refetch()}
          loading={refetch.isFetching}
        >
          {t('banner.retry')}
        </Button>
      )}
      {grace && canManage ? (
        <Button size="sm" loading={portal.isPending} onClick={portal.open}>
          {t('banner.update')}
        </Button>
      ) : null}
    </div>
  );
}

function PlanCard({
  license,
  onOpen,
  canManage,
}: {
  license: License;
  onOpen: (dialog: Dialogs) => void;
  canManage: boolean;
}) {
  const t = useTranslations('license');
  const format = useFormatter();
  const now = useNow();
  const date = (at: string | null) =>
    at ? format.dateTime(new Date(at), 'date') : '';

  const { state } = license;
  const plus = state !== 'free';
  const paid = isPaid(license);
  const server = license.source === 'server';

  const names = {
    monthly: t('plan.name.monthly'),
    six_monthly: t('plan.name.sixMonthly'),
    yearly: t('plan.name.yearly'),
  };
  const cadences = {
    monthly: t('plan.cadence.monthly'),
    six_monthly: t('plan.cadence.sixMonthly'),
    yearly: t('plan.cadence.yearly'),
  };
  const plan = license.plan ? names[license.plan] : null;
  const planCadence = license.plan ? cadences[license.plan] : null;

  const chip = {
    free: t('state.current'),
    trial: t('state.trial'),
    trial_ended: t('state.trialEnded'),
    active: server ? t('state.active') : (plan ?? t('state.active')),
    grace: plan ?? t('state.active'),
    expired: t('state.ended', { date: date(license.renews_at) }),
    in_use: t('state.notActive'),
  }[standing(license)];

  const line = {
    free: t('line.free'),
    trial: t('line.trial'),
    trial_ended: t('line.trialEnded'),
    active:
      server && planCadence
        ? t('line.renewsPlan', {
            plan: planCadence,
            date: date(license.renews_at),
          })
        : t('line.renews', { date: date(license.renews_at) }),
    grace: t('line.grace'),
    expired: t('line.expired'),
    in_use: t('key.inUse'),
  }[standing(license)];

  const left = state === 'trial' ? daysUntil(license.trial_ends_at, now) : null;

  return (
    <section className="mb-4 flex flex-col gap-4 rounded-2xl border border-border-subtle bg-surface p-6">
      <div className="flex flex-wrap items-center gap-5">
        <div className="flex size-12 flex-none items-center justify-center rounded-xl bg-surface-chip text-fg-subtle">
          <StarIcon size="lg" aria-hidden="true" />
        </div>
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <div className="flex items-center gap-2">
            <span className="text-section-title text-fg">
              {plus ? t('name.plus') : t('name.free')}
            </span>
            <Tag variant="soft" tone={paid ? 'brand' : 'neutral'}>
              {chip}
            </Tag>
          </div>
          <span className="text-value text-fg-subtle">{line}</span>
        </div>
        {left !== null ? (
          <div className="flex flex-col items-end text-value text-fg">
            <span>{t('trial.left', { days: left })}</span>
            <span className="text-hint text-fg-subtle">
              {t('trial.ends', { date: date(license.trial_ends_at) })}
            </span>
          </div>
        ) : null}
        <PlanActions license={license} onOpen={onOpen} canManage={canManage} />
      </div>
      {hasKey(license) && license.key_hint ? (
        <KeyLine
          license={license}
          onRemove={canManage ? () => onOpen('remove') : null}
        />
      ) : null}
    </section>
  );
}

/** What the card offers: billing when paid, otherwise a key, a trial or a plan. */
function PlanActions({
  license,
  onOpen,
  canManage,
}: {
  license: License;
  onOpen: (dialog: Dialogs) => void;
  canManage: boolean;
}) {
  const t = useTranslations('license');
  const portal = usePortal();
  const startTrial = useMutation(licenseMutations.startTrial());
  const trialAction = () =>
    startTrial.mutate(undefined, {
      onSuccess: () =>
        toast.success(t('toasts.trialStarted'), {
          description: t('toasts.trialStartedDescription'),
        }),
      onError: () => toast.error(t('toasts.trialFailed')),
    });

  if (!canManage) return null;
  if (isPaid(license)) {
    return (
      <div className="flex flex-wrap gap-2">
        <Button loading={portal.isPending} onClick={portal.open}>
          {t('action.manage')}
        </Button>
      </div>
    );
  }
  if (license.key_in_use) {
    return (
      <Button variant="primary" onClick={() => onOpen('move')}>
        {t('move.action')}
      </Button>
    );
  }
  return (
    <div className="flex flex-wrap gap-2">
      {hasKey(license) ? null : (
        <Button icon={TokensIcon} onClick={() => onOpen('key')}>
          {t('action.enterKey')}
        </Button>
      )}
      {canStartTrial(license) ? (
        <Button
          variant="primary"
          loading={startTrial.isPending}
          onClick={trialAction}
        >
          {t('action.startTrial')}
        </Button>
      ) : (
        <Button variant="primary" onClick={() => onOpen('plan')}>
          {license.state === 'expired'
            ? t('action.renew')
            : t('action.choosePlan')}
        </Button>
      )}
    </div>
  );
}

/** The masked key, where it came from, when it was last checked. */
function KeyLine({
  license,
  onRemove,
}: {
  license: License;
  onRemove: (() => void) | null;
}) {
  const t = useTranslations('license');
  const now = useNow();
  const since = checkedSince(license.last_checked_at, now);
  return (
    <div className="flex flex-wrap items-center gap-3 border-t border-border-divider pt-4 text-value text-fg-subtle">
      <span className="font-mono text-mono text-fg">{license.key_hint}</span>
      <span className="flex-1">
        {license.source === 'server' ? (
          t('key.server')
        ) : since === 'now' ? (
          t('checked.now')
        ) : since === 'today' ? (
          t('checked.today')
        ) : since === 'ago' && license.last_checked_at ? (
          <>
            {t('checked.last')} <RelativeTime at={license.last_checked_at} />
          </>
        ) : null}
      </span>
      {onRemove && canRemoveKey(license) ? (
        <Button variant="ghost" size="sm" onClick={onRemove}>
          {t('action.removeKey')}
        </Button>
      ) : null}
    </div>
  );
}

function Features({ license }: { license: License }) {
  const t = useTranslations('license');
  const on = countOn(license.features);
  const free = license.state === 'free';
  const names = {
    team: t('features.team'),
    roles: t('features.roles'),
    sso: t('features.sso'),
    alerts: t('features.alerts'),
    metricMonitors: t('features.metricMonitors'),
    github: t('features.github'),
    gitlab: t('features.gitlab'),
    retention: t('features.retention'),
    quotas: t('features.quotas'),
    monitors: t('features.monitors'),
    replay: t('features.replay'),
  };
  return (
    <SettingSection
      title={t('features.title')}
      actions={
        <Tag variant="soft" tone={on > 0 ? 'brand' : 'neutral'}>
          {free
            ? FEATURE_ROWS.length
            : on > 0
              ? t('features.on', { count: on })
              : t('features.off', { count: FEATURE_ROWS.length })}
        </Tag>
      }
    >
      <ul className="grid grid-cols-1 @xl:grid-cols-2">
        {FEATURE_ROWS.map((row) => {
          const enabled = license.features[row.code] === true;
          return (
            <li
              key={row.name}
              className="flex items-center gap-3 border-b border-border-divider px-5 py-3 text-value text-fg"
            >
              <span className="flex-1">{names[row.name]}</span>
              {enabled ? (
                <OkIcon
                  size="sm"
                  className="text-fg-brand"
                  aria-label={t('features.enabled')}
                />
              ) : (
                <SecurityIcon
                  size="sm"
                  className="text-fg-subtle"
                  aria-label={t('features.locked')}
                />
              )}
            </li>
          );
        })}
      </ul>
    </SettingSection>
  );
}

/** The reassurance under the list: it depends on where the plan stands. */
function Footer({ license }: { license: License }) {
  const t = useTranslations('license');
  const text = {
    free: t('footer.free'),
    trial: t('footer.trial'),
    trial_ended: t('footer.trialEnded'),
    expired: t('footer.expired'),
    active: license.source === 'server' ? t('footer.server') : null,
    grace: null,
  }[license.state];
  return (
    <p className="flex items-center gap-2 text-hint text-fg-subtle">
      {text}
      {license.state === 'free' ? (
        <a
          href={PRICING_URL}
          target="_blank"
          rel="noopener noreferrer"
          className="ml-auto text-fg-brand hover:underline"
        >
          {t('footer.plans')}
        </a>
      ) : null}
    </p>
  );
}
