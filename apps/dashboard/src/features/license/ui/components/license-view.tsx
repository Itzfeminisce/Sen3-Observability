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
import { useMutation, useSuspenseQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { toast } from 'sonner';
import { useFormatter } from 'use-intl';
import { licenseMutations } from '@/features/license/api/mutations';
import { licenseQueries } from '@/features/license/api/queries';
import {
  canEnterKey,
  canRemoveKey,
  canStartTrial,
  checkedSince,
  countOn,
  daysUntil,
  FEATURE_ROWS,
  hasKey,
  isPaid,
  isUnreachable,
  lineState,
  type Notice,
  noticeFor,
} from '@/features/license/model/license';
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

/** What the next payment needs, or what the last check found. */
function Banner({
  license,
  canManage,
}: {
  license: License;
  canManage: boolean;
}) {
  const t = useTranslations('license');
  const format = useFormatter();
  const now = useNow();
  const notice = noticeFor(license, now);
  if (!notice) return null;
  const date = license.renews_at
    ? format.dateTime(new Date(license.renews_at), 'date')
    : '';
  const text = {
    renews: t('banner.renews', { date }),
    card: t('banner.card', { date }),
    past_due: t('banner.pastDue'),
    grace: t('banner.grace', { days: daysUntil(license.grace_ends_at, now) }),
    offline: t('banner.offline'),
    unreachable: t('banner.unreachable'),
  }[notice];
  if (notice === 'renews') {
    return (
      <p
        role="status"
        className="mb-4 flex items-center gap-3 rounded-lg bg-surface-chip px-4 py-3 text-fg-secondary text-value"
      >
        <RefreshIcon size="sm" aria-hidden="true" />
        {text}
      </p>
    );
  }
  return (
    <div
      role="alert"
      className="mb-4 flex items-center gap-3 rounded-lg bg-sev-warning-surface px-4 py-3 text-value text-sev-warning-fg"
    >
      <WarningIcon size="sm" aria-hidden="true" />
      <span className="flex-1">{text}</span>
      {canManage ? <BannerAction notice={notice} /> : null}
    </div>
  );
}

/** What the owner can do about it: pay, take the key back, or check it again. */
function BannerAction({ notice }: { notice: Exclude<Notice, 'renews'> }) {
  const t = useTranslations('license');
  const portal = usePortal();
  const check = useMutation(licenseMutations.check());
  if (notice === 'past_due' || notice === 'card') {
    return (
      <Button size="sm" loading={portal.isPending} onClick={portal.open}>
        {t('banner.update')}
      </Button>
    );
  }
  return (
    <Button
      size="sm"
      icon={RefreshIcon}
      loading={check.isPending}
      onClick={() =>
        check.mutate(undefined, {
          onError: () => toast.error(t('toasts.keyFailed')),
        })
      }
    >
      {notice === 'grace' ? t('move.action') : t('banner.retry')}
    </Button>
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

  const look = lineState(license, now);
  const renewal = { date: date(license.renews_at) };
  const active = server ? t('state.active') : (plan ?? t('state.active'));

  const chip = {
    free: t('state.current'),
    trial: t('state.trial'),
    trial_ended: t('state.trialEnded'),
    active,
    cancels: active,
    renewing: active,
    past_due: active,
    grace: active,
    expired: t('state.ended'),
    expired_server: t('state.ended'),
    unreachable: t('state.notActive'),
    in_use: t('state.notActive'),
  }[look];

  const line = {
    free: t('line.free'),
    trial: t('line.trial'),
    trial_ended: t('line.trialEnded'),
    active:
      server && planCadence
        ? t('line.renewsPlan', { plan: planCadence, ...renewal })
        : t('line.renews', renewal),
    cancels: t('trial.ends', renewal),
    renewing: t('line.renewing'),
    past_due: t('line.pastDue'),
    grace: t('line.grace'),
    expired: t('line.expired'),
    expired_server: t('line.expiredServer'),
    unreachable: t('line.trialEnded'),
    in_use: t('key.inUse'),
  }[look];

  const left = state === 'trial' ? daysUntil(license.trial_ends_at, now) : null;

  return (
    <section className="mb-4 flex flex-col gap-4 rounded-2xl border border-border-subtle bg-surface p-6">
      <div className="flex flex-wrap items-center gap-5">
        <div className="flex size-12 flex-none items-center justify-center rounded-xl bg-surface-chip text-fg-subtle">
          <StarIcon size="lg" aria-hidden="true" />
        </div>
        <div className="flex min-w-0 grow basis-48 flex-col gap-1">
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

  if (!canManage || isUnreachable(license)) return null;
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
      {canEnterKey(license) ? (
        <Button icon={TokensIcon} onClick={() => onOpen('key')}>
          {t('action.enterKey')}
        </Button>
      ) : null}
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
          {t('action.choosePlan')}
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
  // A failed check is the banner's to tell; "checked just now" would deny it.
  const since = license.offline
    ? null
    : checkedSince(license.last_checked_at, now);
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
