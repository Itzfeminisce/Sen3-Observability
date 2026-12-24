import {
  Button,
  Dialog,
  DialogBody,
  DialogClose,
  DialogFooter,
  DialogHeader,
  Field,
  FieldError,
  FieldLabel,
  Input,
} from '@rustrak/ui';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { toast } from 'sonner';
import { licenseMutations } from '@/features/license/api/mutations';
import { licenseQueries } from '@/features/license/api/queries';
import {
  BILLING_LOGIN_URL,
  hasKey,
  isPaid,
  type KeyRefusal,
  keyRefusal,
  type Plan,
  planUrl,
} from '@/features/license/model/license';
import { isEmailed } from '@/features/license/model/move-key';
import { ApiError } from '@/shared/api/query';
import { PRICING_URL } from '@/shared/config/plus';
import { useTranslations } from '@/shared/i18n/use-translations';
import { usePortal } from '../hooks/use-portal';
import { MovePanel, useMoveKey } from './move-key';

const link = 'text-fg-brand hover:underline';

/** Enters a key: what the server refuses is said under the field. */
export function KeyDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const t = useTranslations('license');
  const setKey = useMutation(licenseMutations.setKey());
  const [key, setValue] = useState('');
  const [refusal, setRefusal] = useState<KeyRefusal | 'ended' | null>(null);
  const { data: license } = useQuery(licenseQueries.current());
  const portal = usePortal();

  const close = (next: boolean) => {
    if (setKey.isPending) return;
    if (!next) {
      setValue('');
      setRefusal(null);
      move.reset();
    }
    onOpenChange(next);
  };

  const activate = async () => {
    setRefusal(null);
    try {
      if (!isPaid(await setKey.mutateAsync(key.trim()))) {
        setRefusal('ended');
        return;
      }
      toast.success(t('toasts.activated'), {
        description: t('toasts.activatedDescription'),
      });
      close(false);
    } catch (error) {
      const found =
        error instanceof ApiError ? keyRefusal(error.error.message) : null;
      if (found) setRefusal(found);
      else toast.error(t('toasts.keyFailed'));
    }
  };
  const move = useMoveKey(() => void activate());
  const problem =
    refusal &&
    {
      invalid_key: [t('key.invalid'), t('key.invalidHint')],
      key_in_use: [
        t('key.inUse'),
        isEmailed(move.step) ? t('move.unconfirmed') : t('key.inUseHint'),
      ],
      ended: [t('key.ended'), t('key.endedHint')],
    }[refusal];

  return (
    <Dialog open={open} onOpenChange={close}>
      <DialogHeader title={t('key.title')} />
      <DialogBody className="flex flex-col gap-3">
        <Field invalid={refusal !== null}>
          <FieldLabel>{t('key.label')}</FieldLabel>
          <Input
            value={key}
            onChange={(e) => {
              setValue(e.target.value);
              setRefusal(null);
              move.reset();
            }}
            placeholder="XXXX-XXXX-XXXX-XXXX"
            invalid={refusal !== null}
            autoComplete="off"
            spellCheck={false}
            className="font-mono"
          />
          {problem ? (
            <FieldError match>
              {problem[0]} <span className="text-fg-subtle">{problem[1]}</span>
            </FieldError>
          ) : null}
        </Field>
        {refusal === 'key_in_use' || move.step ? (
          <MovePanel
            step={move.step}
            isPending={move.isPending}
            onAsk={() => move.ask(key.trim())}
          />
        ) : null}
      </DialogBody>
      <DialogFooter
        hint={
          <span className="flex items-center gap-3">
            <a
              href={PRICING_URL}
              target="_blank"
              rel="noopener noreferrer"
              className={link}
            >
              {t('key.get')}
            </a>
            {refusal === 'key_in_use' ? (
              license && hasKey(license) ? (
                <button type="button" className={link} onClick={portal.open}>
                  {t('key.billing')}
                </button>
              ) : (
                <a
                  href={BILLING_LOGIN_URL}
                  target="_blank"
                  rel="noopener noreferrer"
                  className={link}
                >
                  {t('key.billing')}
                </a>
              )
            ) : null}
          </span>
        }
      >
        <DialogClose
          render={<Button variant="secondary">{t('cancel')}</Button>}
        />
        <Button
          variant="primary"
          loading={setKey.isPending}
          disabled={key.trim() === ''}
          onClick={() => void activate()}
        >
          {t('key.activate')}
        </Button>
      </DialogFooter>
    </Dialog>
  );
}

const PLANS: readonly {
  plan: Plan;
  save: 'sixMonthly' | 'yearly' | null;
  perMonth: string;
  total: string | null;
}[] = [
  {
    plan: 'monthly',
    save: null,
    perMonth: '$12',
    total: null,
  },
  {
    plan: 'six_monthly',
    save: 'sixMonthly',
    perMonth: '$10',
    total: '$60',
  },
  {
    plan: 'yearly',
    save: 'yearly',
    perMonth: '$9',
    total: '$108',
  },
];

/** Picks a billing period, then opens checkout on the site. */
export function PlanDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const t = useTranslations('license');
  const [plan, setPlan] = useState<Plan>('yearly');
  const names = {
    monthly: t('plan.name.monthly'),
    six_monthly: t('plan.name.sixMonthly'),
    yearly: t('plan.name.yearly'),
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogHeader title={t('plan.title')} />
      <DialogBody>
        <fieldset className="flex flex-col gap-2">
          <legend className="mb-2 text-hint text-fg-subtle">
            {t('plan.billing')}
          </legend>
          {PLANS.map((p) => (
            <label
              key={p.plan}
              className="flex cursor-pointer items-center gap-3 rounded-lg border border-border-subtle px-4 py-3 has-checked:border-fg-brand"
            >
              <input
                type="radio"
                name="plan"
                checked={plan === p.plan}
                onChange={() => setPlan(p.plan)}
                className="accent-[var(--color-fg-brand)]"
              />
              <span className="flex-1">
                <span className="text-value font-medium text-fg">
                  {names[p.plan]}
                </span>
                {p.save ? (
                  <span className="ml-2 text-hint text-fg-brand">
                    {p.save === 'yearly'
                      ? t('plan.save.yearly')
                      : t('plan.save.sixMonthly')}
                  </span>
                ) : null}
                <span className="block text-hint text-fg-subtle">
                  {t('plan.perMonth', { price: p.perMonth })}
                </span>
              </span>
              <span className="text-value text-fg tabular-nums">
                {p.total ?? p.perMonth}
              </span>
            </label>
          ))}
        </fieldset>
      </DialogBody>
      <DialogFooter hint={t('plan.same')}>
        <DialogClose
          render={<Button variant="secondary">{t('cancel')}</Button>}
        />
        <Button
          variant="primary"
          render={(props) => (
            <a
              {...props}
              href={planUrl(plan)}
              target="_blank"
              rel="noopener noreferrer"
            >
              {props.children}
            </a>
          )}
          onClick={() => onOpenChange(false)}
        >
          {t('plan.checkout')}
        </Button>
      </DialogFooter>
    </Dialog>
  );
}

/** Confirms taking the key off this install. */
export function RemoveKeyDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const t = useTranslations('license');
  const remove = useMutation(licenseMutations.removeKey());

  return (
    <Dialog
      alert
      open={open}
      onOpenChange={(o) => !remove.isPending && onOpenChange(o)}
    >
      <DialogHeader title={t('remove.title')} description={t('remove.body')} />
      <DialogFooter>
        <DialogClose
          render={<Button variant="secondary">{t('cancel')}</Button>}
        />
        <Button
          variant="danger-primary"
          loading={remove.isPending}
          onClick={async () => {
            try {
              await remove.mutateAsync();
              onOpenChange(false);
            } catch {
              toast.error(t('toasts.removeFailed'));
            }
          }}
        >
          {t('remove.confirm')}
        </Button>
      </DialogFooter>
    </Dialog>
  );
}
