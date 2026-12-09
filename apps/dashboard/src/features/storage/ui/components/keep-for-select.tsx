import { Select, SelectItem } from '@rustrak/ui';
import { presetsWith } from '@/features/storage/model/retention';
import { useTranslations } from '@/shared/i18n/use-translations';
import { PlusChip } from '@/shared/ui/components/plus';
import { usePlusLocked } from '@/shared/ui/components/plus-access';

const FOREVER = 'forever';
const FREE_DAYS = 30;

/** How long a kind of data is kept: a few presets, or forever. */
export function KeepForSelect({
  id,
  value,
  onChange,
  disabled,
  label,
}: {
  id?: string;
  value: number | null;
  onChange: (days: number | null) => void;
  disabled?: boolean;
  /** Names the select when no visible label points at it. */
  label?: string;
}) {
  const t = useTranslations('storage');
  const locked = usePlusLocked('retention');
  // Longer than the free 30 days stays pickable only where it already is.
  const shut = (option: string) =>
    locked &&
    (option === FOREVER || Number(option) > FREE_DAYS) &&
    option !== (value === null ? FOREVER : String(value));
  const name = (option: string) =>
    option === FOREVER
      ? t('keep.forever')
      : t('keep.days', { count: Number(option) });

  const options = presetsWith(value).map((days) =>
    days === null ? FOREVER : String(days),
  );

  return (
    <div className="flex items-center gap-2">
      <Select
        id={id}
        aria-label={label}
        value={value === null ? FOREVER : String(value)}
        onValueChange={(option) =>
          onChange(option === FOREVER ? null : Number(option))
        }
        items={Object.fromEntries(options.map((o) => [o, name(o)]))}
        disabled={disabled}
      >
        {options.map((option) => (
          <SelectItem key={option} value={option} disabled={shut(option)}>
            {name(option)}
          </SelectItem>
        ))}
      </Select>
      <PlusChip feature="retention" />
    </div>
  );
}
