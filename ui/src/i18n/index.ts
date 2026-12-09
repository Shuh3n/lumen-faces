import i18next from "i18next";
import { initReactI18next } from "react-i18next";

import en from "./en.json";
import es from "./es.json";
import { type Language, readSavedLanguage, resolveLanguage, saveLanguage } from "./language";

export const resources = { en: { translation: en }, es: { translation: es } } as const;

// Typed keys: a typo in `t("...")` is a compile error.
declare module "i18next" {
  interface CustomTypeOptions {
    defaultNS: "translation";
    resources: (typeof resources)["en"];
  }
}

function applyDocumentLanguage(language: string): void {
  if (typeof document !== "undefined") document.documentElement.lang = language;
}

void i18next.use(initReactI18next).init({
  resources,
  lng: resolveLanguage(
    readSavedLanguage(),
    typeof navigator === "undefined" ? undefined : navigator.language,
  ),
  fallbackLng: "en",
  interpolation: { escapeValue: false },
  initAsync: false,
  returnNull: false,
});

applyDocumentLanguage(i18next.language);
i18next.on("languageChanged", applyDocumentLanguage);

/** Switches language and remembers the choice. */
export async function setLanguage(language: Language): Promise<void> {
  saveLanguage(language);
  await i18next.changeLanguage(language);
}

export default i18next;
