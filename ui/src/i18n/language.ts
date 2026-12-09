export type Language = "es" | "en";

export const LANGUAGES: readonly Language[] = ["es", "en"];
export const LANGUAGE_STORAGE_KEY = "lumen.language";

function isLanguage(value: unknown): value is Language {
  return value === "es" || value === "en";
}

/** Saved choice wins; otherwise follow the system (WebView mirrors Windows); else English. */
export function resolveLanguage(saved: string | null, systemLanguage: string | undefined): Language {
  if (isLanguage(saved)) return saved;
  return systemLanguage?.toLowerCase().startsWith("es") ? "es" : "en";
}

export function readSavedLanguage(): string | null {
  try {
    return localStorage.getItem(LANGUAGE_STORAGE_KEY);
  } catch {
    return null;
  }
}

export function saveLanguage(language: Language): void {
  try {
    localStorage.setItem(LANGUAGE_STORAGE_KEY, language);
  } catch {
    // Private mode or storage disabled: the choice just won't survive a restart.
  }
}
