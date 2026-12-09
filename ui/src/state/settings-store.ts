import { create } from "zustand";
import { persist } from "zustand/middleware";

import type { EngineOptions, EnginePreference } from "../api";

interface SettingsStore {
  engine: EnginePreference;
  setEngine: (engine: EnginePreference) => void;
}

/** UI preferences, saved on this computer (localStorage). Language lives in i18n/language. */
export const useSettingsStore = create<SettingsStore>()(
  persist(
    (set) => ({
      engine: "auto",
      setEngine: (engine) => set({ engine }),
    }),
    { name: "lumen.settings", partialize: (state) => ({ engine: state.engine }) },
  ),
);

/** Automatic means "let the app decide": no options at all. */
export function engineOptionsFor(engine: EnginePreference): EngineOptions | null {
  return engine === "auto" ? null : { ep: engine, recognizer: null };
}
