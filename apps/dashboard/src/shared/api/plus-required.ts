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

/** The server's answer to a gated write. */
export const isPlusRequired = (error: unknown): boolean =>
  typeof error === 'object' &&
  error !== null &&
  'error' in error &&
  typeof error.error === 'object' &&
  error.error !== null &&
  'status' in error.error &&
  error.error.status === 402;
