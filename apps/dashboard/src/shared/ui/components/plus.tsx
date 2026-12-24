import { Button, NewIcon, Popover, StarIcon } from '@rustrak/ui';
import type { ReactNode } from 'react';
import {
  FREE_MONITORS,
  type PlusFeature,
  PRICING_URL,
} from '@/shared/config/plus';
import { useTranslations } from '@/shared/i18n/use-translations';
import { usePlus, usePlusLocked } from './plus-access';

type Key = `features.${PlusFeature}.name` | `features.${PlusFeature}.benefit`;

/** The popover's body: what the feature is, then the two ways forward. */
export function PlusPanel({ feature }: { feature: PlusFeature | null }) {
  const t = useTranslations('plus');
  const { canTrial, startTrial, trialPending } = usePlus();
  const name = feature
    ? t(`features.${feature}.name` as Key)
    : t('generic.name');
  const benefit = feature
    ? t(`features.${feature}.benefit` as Key)
    : t('generic.benefit');
  return (
    <div className="flex w-72 flex-col gap-3 p-4">
      <div className="flex flex-col gap-1">
        <p className="font-medium text-body text-fg">{name}</p>
        <p className="text-fg-subtle text-hint">{benefit}</p>
      </div>
      <div className="flex gap-2">
        {canTrial ? (
          <Button variant="primary" loading={trialPending} onClick={startTrial}>
            {t('startTrial')}
          </Button>
        ) : null}
        <Button
          render={(props) => (
            <a
              {...props}
              href={PRICING_URL}
              target="_blank"
              rel="noopener noreferrer"
            >
              {props.children}
            </a>
          )}
        >
          {t('seePlans')}
        </Button>
      </div>
    </div>
  );
}

const chip =
  'inline-flex h-5 shrink-0 cursor-pointer items-center gap-1 rounded-full bg-success-surface px-1.5 font-medium text-fg-brand text-hint outline-none focus-visible:ring-2';

/** The lime "Plus" chip by a shut control; its click opens the popover. */
export function PlusChip({
  feature,
  className,
}: {
  feature: PlusFeature;
  className?: string;
}) {
  const t = useTranslations('plus');
  if (!usePlusLocked(feature)) return null;
  return (
    <Popover
      align="end"
      trigger={
        <button
          type="button"
          aria-label={t('chipLabel', {
            feature: t(`features.${feature}.name` as Key),
          })}
          className={`${chip} ${className ?? ''}`}
        >
          <StarIcon size="sm" aria-hidden="true" />
          {t('chip')}
        </button>
      }
    >
      <PlusPanel feature={feature} />
    </Popover>
  );
}

/** A list's inline row: what is shut, and the trial where one can be started. */
export function PlusHint({
  feature,
}: {
  feature: 'alerts' | 'sso' | 'quotas' | 'replay';
}) {
  const t = useTranslations('plus');
  const { canTrial, startTrial, trialPending } = usePlus();
  if (!usePlusLocked(feature)) return null;
  return (
    <div className="flex items-center gap-3 text-fg-subtle text-hint">
      <span className={chip}>
        <StarIcon size="sm" aria-hidden="true" />
        {t('chip')}
      </span>
      <span>{t(`hint.${feature}`)}</span>
      {canTrial ? (
        <Button size="sm" loading={trialPending} onClick={startTrial}>
          {t('startTrial')}
        </Button>
      ) : null}
    </div>
  );
}

/** "1 of 1 free", for a Free install that has used its monitor. */
export function MonitorQuota({ count }: { count: number }) {
  const t = useTranslations('plus');
  if (!usePlusLocked('monitors') || count < FREE_MONITORS) return null;
  return (
    <span className="whitespace-nowrap text-fg-subtle text-hint">
      {t('freeCount', { used: FREE_MONITORS, limit: FREE_MONITORS })}
    </span>
  );
}

/** The list header's "New monitor": shut, with the Plus chip, once the free one exists. */
export function LockedNewMonitor({
  count,
  label,
  children,
}: {
  count: number;
  label: string;
  /** The live button, when the install is not shut. */
  children: ReactNode;
}) {
  const shut = usePlusLocked('monitors') && count >= FREE_MONITORS;
  if (!shut) return <>{children}</>;
  return (
    <div className="flex items-center gap-2.5">
      <MonitorQuota count={count} />
      <Button variant="secondary" icon={NewIcon} disabled>
        {label}
      </Button>
      <PlusChip feature="monitors" />
    </div>
  );
}

/** The form footer's note on a monitor past the free one: the count and the chip. */
export function ExtraMonitorNote({ count }: { count: number }) {
  if (count === 0) return null;
  return (
    <>
      <MonitorQuota count={count} />
      <PlusChip feature="monitors" />
    </>
  );
}
