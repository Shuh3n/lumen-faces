import i18next from "i18next";
import { initReactI18next } from "react-i18next";

import { LANG_FADE_MS, motionEnabled } from "../lib/motion";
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

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
/** Resolves once the browser has painted what React just rendered (two frames). */
const painted = () =>
  typeof requestAnimationFrame === "function"
    ? new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())))
    : wait(32);
let switchId = 0;

/**
 * Switches language and remembers the choice. With motion on, the page fades out, the text changes
 * while nothing is visible, and the page fades back in (CSS in styles.css, driven by two classes on
 * <html>); with reduced motion, or no `matchMedia`, the text just changes.
 */
export async function setLanguage(language: Language): Promise<void> {
  saveLanguage(language);
  const root = typeof document === "undefined" ? null : document.documentElement;
  const idle = !root?.classList.contains("lang-fading");
  if (!root || !motionEnabled() || (idle && i18next.language === language)) {
    await i18next.changeLanguage(language);
    return;
  }
  const mine = ++switchId;
  root.classList.add("lang-fading", "lang-out");
  await wait(LANG_FADE_MS);
  // A newer request owns the rest of the fade (and the final language).
  if (mine !== switchId) return;
  await i18next.changeLanguage(language);
  await painted(); // the new text is on screen, still invisible, before the fade back in
  if (mine === switchId) root.classList.remove("lang-out");
  await wait(LANG_FADE_MS);
  if (mine === switchId) root.classList.remove("lang-fading");
}

export default i18next;
