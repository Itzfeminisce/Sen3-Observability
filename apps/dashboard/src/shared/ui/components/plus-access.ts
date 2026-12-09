import { createContext, use } from 'react';
import type { PlusFeature } from '@/shared/config/plus';

/** What the frame knows about the license, for features that may not import it. */
export interface PlusAccess {
  locked: (feature: PlusFeature) => boolean;
  /** An owner on a Free install: the one reader who can start the trial. */
  canTrial: boolean;
  startTrial: () => void;
  trialPending: boolean;
}

const OPEN: PlusAccess = {
  locked: () => false,
  canTrial: false,
  startTrial: () => {},
  trialPending: false,
};

const PlusContext = createContext<PlusAccess>(OPEN);

export const PlusProvider = PlusContext.Provider;

export const usePlus = () => use(PlusContext);

/** Whether the control for `feature` is shut on this install. */
export const usePlusLocked = (feature: PlusFeature) =>
  usePlus().locked(feature);
