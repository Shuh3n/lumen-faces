import { useTranslation } from "react-i18next";

import { Reveal } from "../../components/motion";
import { Checkbox } from "../../components/ui/checkbox";
import { useSaveUpdateConsent, useUpdateConsent } from "../../state/updates";

/** The on/off switch for the optional update check, in plain sight: it is a privacy choice. */
export function UpdateCheckSetting() {
  const { t } = useTranslation();
  const consent = useUpdateConsent();
  const save = useSaveUpdateConsent();

  return (
    <section aria-labelledby="updates-title" className="space-y-2">
      <h3 id="updates-title" className="text-lg font-bold">
        {t("updates.setting.title")}
      </h3>
      <label htmlFor="update-check" className="flex min-h-11 items-center gap-3 rounded-md px-2 transition-interactive hover:bg-primary-soft">
        <Checkbox
          id="update-check"
          checked={consent.data === "enabled"}
          disabled={consent.data === undefined || save.isPending}
          onCheckedChange={(checked) => save.mutate(checked === true)}
        />
        <span className="font-bold">{t("updates.setting.label")}</span>
      </label>
      <p className="text-muted">{t("updates.setting.help")}</p>
      <Reveal show={save.isError}>
        <p role="alert" className="font-semibold text-danger-ink">
          {t("updates.saveFailed")}
        </p>
      </Reveal>
    </section>
  );
}
