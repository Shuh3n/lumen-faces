import { create } from "zustand";

import { defaultChoices, type ShareChoices } from "../features/share/share-logic";

interface ShareStore {
  /** What is ticked. `null` until the person touches it (then the share step offers defaults). */
  choices: ShareChoices | null;
  /** The people gallery asked to export one person: the home should open the share step. */
  requested: boolean;
  setChoices: (choices: ShareChoices) => void;
  /** "Export only Ana": keeps the other choices and asks for the share step. */
  exportOnly: (person: NonNullable<ShareChoices["person"]>, projectName: string) => void;
  /** The home opened the share step for the request. */
  consumeRequest: () => void;
  reset: () => void;
}

export const useShareStore = create<ShareStore>((set) => ({
  choices: null,
  requested: false,
  setChoices: (choices) => set({ choices }),
  exportOnly: (person, projectName) =>
    set((state) => ({
      choices: { ...(state.choices ?? defaultChoices(projectName)), person },
      requested: true,
    })),
  consumeRequest: () => set({ requested: false }),
  reset: () => set({ choices: null, requested: false }),
}));
