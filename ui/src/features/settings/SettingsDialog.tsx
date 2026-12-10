import { useTranslation } from "react-i18next";

import type { EnginePreference } from "../../api";
import { Checkbox } from "../../components/ui/checkbox";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "../../components/ui/collapsible";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "../../components/ui/dialog";
import { RadioGroup, RadioItem } from "../../components/ui/radio-group";
import { setLanguage } from "../../i18n";
import { type Language, LANGUAGES } from "../../i18n/language";
import { useProjectSummary } from "../../state/queries";
import { useSettingsStore } from "../../state/settings-store";
import { CalibrationCard } from "../calibration/CalibrationCard";
import { AppVersion } from "./AppVersion";
import { HelpSection, PrivacySection } from "./PrivacyAndHelp";
import { UpdateCheckSetting } from "./UpdateCheckSetting";

const ENGINES: readonly EnginePreference[] = ["auto", "dml", "cpu"];

export function SettingsDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const { t, i18n } = useTranslation();
  const engine = useSettingsStore((s) => s.engine);
  const setEngine = useSettingsStore((s) => s.setEngine);
  const lowPower = useSettingsStore((s) => s.lowPower);
  const setLowPower = useSettingsStore((s) => s.setLowPower);
  const language: Language = i18n.language.startsWith("es") ? "es" : "en";
  const projectOpen = Boolean(useProjectSummary().data);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent closeLabel={t("common.close")} aria-describedby={undefined}>
        <DialogTitle>{t("settings.title")}</DialogTitle>
        <DialogDescription className="sr-only">{t("settings.title")}</DialogDescription>

        <div className="mt-6 space-y-8">
          <fieldset className="space-y-2">
            <legend className="mb-2 text-lg font-bold">{t("settings.language")}</legend>
            <RadioGroup value={language} onValueChange={(value) => void setLanguage(value as Language)} aria-label={t("settings.language")}>
              {LANGUAGES.map((code) => (
                <Choice key={code} id={`lang-${code}`} value={code} label={t(`settings.languages.${code}`)} />
              ))}
            </RadioGroup>
          </fieldset>

          {/* A privacy choice, so in plain sight and not under Advanced. */}
          <UpdateCheckSetting />

          {/* Plain sight, not under Advanced: only meaningful with a project open. */}
          {projectOpen && (
            <>
              <PrivacySection />
              <HelpSection />
            </>
          )}

          <Collapsible>
            <CollapsibleTrigger className="-ml-2 text-lg">{t("settings.advanced")}</CollapsibleTrigger>
            <CollapsibleContent className="mt-3 space-y-4 rounded-md border border-border bg-sunken p-4">
              <p className="text-muted">{t("settings.advancedHint")}</p>
              <fieldset className="space-y-2">
                <legend className="mb-1 font-bold">{t("settings.engine")}</legend>
                <p className="text-muted">{t("settings.engineHelp")}</p>
                <RadioGroup
                  value={engine}
                  onValueChange={(value) => setEngine(value as EnginePreference)}
                  aria-label={t("settings.engine")}
                >
                  {ENGINES.map((choice) => (
                    <Choice key={choice} id={`engine-${choice}`} value={choice} label={t(`settings.engineOptions.${choice}`)} />
                  ))}
                </RadioGroup>
                <label htmlFor="low-power" className="flex min-h-11 items-center gap-3 rounded-md px-2 transition-interactive hover:bg-primary-soft">
                  <Checkbox id="low-power" checked={lowPower} onCheckedChange={(checked) => setLowPower(checked === true)} />
                  <span className="font-bold">{t("settings.lowPower")}</span>
                </label>
                <p className="text-muted">{t("settings.lowPowerHelp")}</p>
                <p className="text-muted">{t("settings.engineApplies")}</p>
              </fieldset>
              {/* Only meaningful while a project is open: it learns from that project's answers. */}
              {projectOpen && <CalibrationCard />}
            </CollapsibleContent>
          </Collapsible>

          <AppVersion />
        </div>
      </DialogContent>
    </Dialog>
  );
}

/** The whole row is the click target (>= 44 px), not just the 24 px dot. */
function Choice({ id, value, label }: { id: string; value: string; label: string }) {
  return (
    <label htmlFor={id} className="flex min-h-11 items-center gap-3 rounded-md px-2 transition-interactive hover:bg-primary-soft">
      <RadioItem id={id} value={value} />
      <span>{label}</span>
    </label>
  );
}
