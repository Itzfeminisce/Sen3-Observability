import {
  Button,
  Dialog,
  DialogBody,
  DialogClose,
  DialogFooter,
  DialogHeader,
} from '@rustrak/ui';
import { useMutation } from '@tanstack/react-query';
import { useState } from 'react';
import { toast } from 'sonner';
import { licenseMutations } from '@/features/license/api/mutations';
import {
  isEmailed,
  type MoveStep,
  moveFailure,
  takeover,
} from '@/features/license/model/move-key';
import { SUPPORT_EMAIL } from '@/shared/config/plus';
import { useTranslations } from '@/shared/i18n/use-translations';
import { retryWindow } from '@/shared/lib/error-copy';

/**
 * Asks for a key another server holds to be moved here. `onFree` runs when
 * nobody holds it any more, so there is nothing to confirm.
 */
export function useMoveKey(onFree: () => void) {
  const [step, setStep] = useState<MoveStep | null>(null);
  const mutation = useMutation(licenseMutations.moveKey());
  return {
    step,
    isPending: mutation.isPending,
    reset: () => setStep(null),
    /** The key typed, or none for the one this install has. */
    ask: (key?: string) =>
      mutation.mutate(key, {
        onSuccess: ({ status }) => {
          setStep(status === 'sent' ? { kind: 'sent' } : null);
          if (status === 'free') onFree();
        },
        onError: ({ error }) => setStep(moveFailure(error)),
      }),
  };
}

/** Where the focus goes when the button it was on is gone. */
const focusOnMount = (link: HTMLAnchorElement | null) => link?.focus();

/** Offers the move, then says where it stands. */
export function MovePanel({
  step,
  isPending,
  onAsk,
}: {
  step: MoveStep | null;
  isPending: boolean;
  onAsk: () => void;
}) {
  const t = useTranslations('license');
  const tRoot = useTranslations();
  const support = () => (
    <a
      ref={step?.kind === 'support' ? focusOnMount : undefined}
      href={`mailto:${SUPPORT_EMAIL}`}
      className="text-fg-brand hover:underline"
    >
      {SUPPORT_EMAIL}
    </a>
  );
  const text = () => {
    switch (step?.kind) {
      case undefined:
        return t('move.offer');
      case 'sent':
        return t('move.sent');
      case 'wait':
        return t('move.wait', {
          when: retryWindow(step.seconds, tRoot),
        });
      case 'support':
        return t.rich('move.support', { mail: support });
      case 'failed':
        return t.rich('move.failed', { mail: support });
    }
  };
  return (
    <div className="flex items-center gap-4 rounded-lg border border-border-subtle bg-surface-chip p-3 max-sm:flex-col max-sm:items-start">
      <p role="status" className="min-w-0 flex-1 text-fg-secondary text-value">
        {text()}
      </p>
      {step?.kind === 'support' ? null : (
        <Button size="sm" loading={isPending} onClick={onAsk}>
          {step === null
            ? t('move.action')
            : step.kind === 'failed'
              ? t('banner.retry')
              : t('move.again')}
        </Button>
      )}
    </div>
  );
}

/** Moves the key this install already has back or over from another server. */
export function MoveKeyDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const t = useTranslations('license');
  const check = useMutation(licenseMutations.check());
  const [refused, setRefused] = useState(false);

  const close = (next: boolean) => {
    if (check.isPending) return;
    if (!next) {
      move.reset();
      setRefused(false);
    }
    onOpenChange(next);
  };

  const activate = () => {
    setRefused(false);
    check.mutate(undefined, {
      onSuccess: (license) => {
        const result = takeover(license);
        if (result === 'in_use') {
          setRefused(true);
          return;
        }
        if (result === 'failed') {
          toast.error(t('toasts.keyFailed'));
          return;
        }
        toast.success(t('toasts.activated'), {
          description: t('toasts.activatedDescription'),
        });
        close(false);
      },
      onError: () => toast.error(t('toasts.keyFailed')),
    });
  };
  const move = useMoveKey(activate);

  return (
    <Dialog open={open} onOpenChange={close}>
      <DialogHeader title={t('move.title')} description={t('key.inUse')} />
      <DialogBody className="flex flex-col gap-3">
        <MovePanel
          step={move.step}
          isPending={move.isPending}
          onAsk={() => move.ask()}
        />
        <p role="alert" className="text-danger-fg text-hint empty:hidden">
          {refused
            ? isEmailed(move.step)
              ? t('move.unconfirmed')
              : t('key.inUseHint')
            : null}
        </p>
      </DialogBody>
      <DialogFooter>
        <DialogClose
          render={<Button variant="secondary">{t('cancel')}</Button>}
        />
        <Button variant="primary" loading={check.isPending} onClick={activate}>
          {t('key.activate')}
        </Button>
      </DialogFooter>
    </Dialog>
  );
}
