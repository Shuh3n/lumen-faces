import { useTranslation } from "react-i18next";

import { setLanguage } from "../i18n";
import { type Language, LANGUAGES } from "../i18n/language";
import { cn } from "../lib/utils";

/** "Español | English": two plain links, the current one marked. Each name is in its own language. */
export function LanguageSwitch() {
  const { t, i18n } = useTranslation();
  const current: Language = i18n.language.startsWith("es") ? "es" : "en";
  return (
    <nav aria-label={t("settings.language")} className="flex items-center">
      {LANGUAGES.map((code, index) => (
        <span key={code} className="flex items-center">
          {index > 0 && (
            <span aria-hidden className="text-border-strong">
              |
            </span>
          )}
          <button
            type="button"
            lang={code}
            aria-current={code === current ? "true" : undefined}
            onClick={() => void setLanguage(code)}
            className={cn(
              "inline-flex min-h-11 items-center rounded-md px-2.5 underline-offset-4",
              code === current ? "font-bold text-ink" : "text-muted underline hover:text-ink",
            )}
          >
            {t(`settings.languages.${code}`)}
          </button>
        </span>
      ))}
    </nav>
  );
}
