import { create } from "zustand";
import { persist } from "zustand/middleware";

import type { EngineOptions, EnginePreference } from "../api";

interface SettingsStore {
  engine: EnginePreference;
  setEngine: (engine: EnginePreference) => void;
  /** Low-power mode: half the threads so the computer stays usable while processing. */
  lowPower: boolean;
  setLowPower: (lowPower: boolean) => void;
}

/** UI preferences, saved on this computer (localStorage). Language lives in i18n/language. */
export const useSettingsStore = create<SettingsStore>()(
  persist(
    (set) => ({
      engine: "auto",
      setEngine: (engine) => set({ engine }),
      lowPower: false,
      setLowPower: (lowPower) => set({ lowPower }),
    }),
    { name: "lumen.settings", partialize: (state) => ({ engine: state.engine, lowPower: state.lowPower }) },
  ),
);

/** Automatic without low power means "let the app decide": no options at all. */
export function engineOptionsFor(engine: EnginePreference, lowPower = false): EngineOptions | null {
  if (engine === "auto" && !lowPower) return null;
  const options: EngineOptions = { ep: engine === "auto" ? null : engine, recognizer: null };
  return lowPower ? { ...options, lowPower: true } : options;
}
