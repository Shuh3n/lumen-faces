import { useTranslation } from "react-i18next";

/** The app's version, so whoever helps can tell which build is installed. */
export function AppVersion() {
  const { t } = useTranslation();
  return <p className="text-muted">{t("settings.version", { version: __APP_VERSION__ })}</p>;
}
