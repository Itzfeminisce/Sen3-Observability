import {
  Button,
  CloseIcon,
  Dialog,
  DialogBody,
  DialogHeader,
  StarIcon,
} from '@rustrak/ui';
import { useMutation, useQuery } from '@tanstack/react-query';
import { type ReactNode, useEffect, useMemo, useState } from 'react';
import { toast } from 'sonner';
import { licenseMutations } from '@/features/license/api/mutations';
import { licenseQueries } from '@/features/license/api/queries';
import {
  bannerDismissKey,
  bannerFor,
  canStartTrial,
  isLocked,
  trialChipDays,
} from '@/features/license/model/license';
import { plusRequired } from '@/shared/api/plus-required';
import { useNow } from '@/shared/i18n/use-now';
import { useTranslations } from '@/shared/i18n/use-translations';
import { Link } from '@/shared/ui/components/link';
import { PlusPanel } from '@/shared/ui/components/plus';
import {
  type PlusAccess,
  PlusProvider,
} from '@/shared/ui/components/plus-access';
import { usePermissionsLater } from '@/shared/ui/hooks/use-permissions';

/**
 * Tells every gated control whether Plus is on, and opens the popover when a
 * write comes back `402`. Nothing is locked until the license has answered.
 */
export function PlusFrame({ children }: { children: ReactNode }) {
  const t = useTranslations('plus');
  const tLicense = useTranslations('license');
  const { data: license } = useQuery(licenseQueries.current());
  const { isOwner } = usePermissionsLater();
  const startTrial = useMutation(licenseMutations.startTrial());
  const [refused, setRefused] = useState(false);

  useEffect(() => plusRequired.subscribe(() => setRefused(true)), []);

  const access = useMemo<PlusAccess>(
    () => ({
      locked: (feature) => isLocked(license, feature),
      canTrial: isOwner && license !== undefined && canStartTrial(license),
      trialPending: startTrial.isPending,
      startTrial: () =>
        startTrial.mutate(undefined, {
          onSuccess: () => {
            setRefused(false);
            toast.success(tLicense('toasts.trialStarted'), {
              description: tLicense('toasts.trialStartedDescription'),
            });
          },
          onError: () => toast.error(tLicense('toasts.trialFailed')),
        }),
    }),
    [license, isOwner, startTrial, tLicense],
  );

  return (
    <PlusProvider value={access}>
      {children}
      <Dialog open={refused} onOpenChange={setRefused} size="sm">
        <DialogHeader title={t('chip')} />
        <DialogBody>
          <PlusPanel feature={null} />
        </DialogBody>
      </Dialog>
    </PlusProvider>
  );
}

function storedDismissal(key: string): boolean {
  try {
    return localStorage.getItem(key) !== null;
  } catch {
    return false;
  }
}

/** The slim bar: a trial ending within a week, or a lapse still in grace. */
export function TrialBanner() {
  const t = useTranslations('plus');
  const tLicense = useTranslations('license');
  const { data: license } = useQuery(licenseQueries.current());
  const { isOwner } = usePermissionsLater();
  const now = useNow();
  const bar = license ? bannerFor(license, now) : null;
  const key = license && bar ? bannerDismissKey(license, bar.kind) : null;
  const [dismissedKey, setDismissedKey] = useState<string | null>(null);
  if (!bar || !key || dismissedKey === key || storedDismissal(key)) return null;

  return (
    <div
      role="status"
      className="relative flex min-h-10 shrink-0 items-center justify-center gap-3 border-brand/20 border-b bg-success-surface py-1 ps-11 pe-12 text-body text-fg"
    >
      <StarIcon size="md" className="text-fg-brand" aria-hidden="true" />
      <span>
        {bar.kind === 'grace'
          ? tLicense('banner.grace', { days: bar.days })
          : t('banner.trial', { days: bar.days })}
      </span>
      {isOwner ? (
        <Button
          variant="primary"
          size="sm"
          render={<Link href="/settings/license" />}
        >
          {bar.kind === 'grace' ? tLicense('banner.update') : t('choosePlan')}
        </Button>
      ) : null}
      <Button
        variant="ghost"
        size="sm"
        icon={CloseIcon}
        aria-label={t('dismiss')}
        className="absolute end-3"
        onClick={() => {
          try {
            localStorage.setItem(key, '1');
          } catch {
            // Storage is off: the bar stays dismissed for this visit only.
          }
          setDismissedKey(key);
        }}
      />
    </div>
  );
}

/** "Plus · 3d" beside Settings for the length of the trial. */
export function useTrialChip(): string | null {
  const t = useTranslations('plus');
  const { data: license } = useQuery(licenseQueries.current());
  const now = useNow();
  const days = license ? trialChipDays(license, now) : null;
  return days === null ? null : t('sidebar', { days });
}
