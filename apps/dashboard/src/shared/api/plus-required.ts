/** A write the server refused with `402 plus_required`: who listens opens the Plus popover. */
const listeners = new Set<() => void>();

export const plusRequired = {
  emit: () => {
    for (const listener of listeners) listener();
  },
  subscribe: (listener: () => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
};

/** The server's answer to a gated write: a bare `RustrakError` or an `ApiError` holding one. */
export const isPlusRequired = (error: unknown): boolean => {
  const status = (value: unknown): unknown =>
    typeof value === 'object' && value !== null && 'status' in value
      ? value.status
      : undefined;
  if (status(error) === 402) return true;
  return (
    typeof error === 'object' &&
    error !== null &&
    'error' in error &&
    status(error.error) === 402
  );
};
