import { useQueryClient } from "@tanstack/react-query";
import { LifeBuoy, ShieldAlert } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { api, pickSaveFile } from "../../api";
import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { Spinner } from "../../components/ui/spinner";
import { toUserError } from "../../lib/errors";
import { useJobStore } from "../../state/job-store";
import { queryKeys, refreshSummary } from "../../state/queries";
import { PurgeDialog, type PurgeStatus } from "./PurgeDialog";

/** "Privacy": delete the face data. Always in plain sight, never under Advanced options. */
export function PrivacySection() {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const [status, setStatus] = useState<PurgeStatus>("idle");
  const [result, setResult] = useState<{ faces: number; referencePhotos: number } | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  async function purge() {
    setStatus("working");
    setErrorMessage(null);
    const jobs = useJobStore.getState();
    jobs.dispatch({ type: "job-started", job: "privacy" });
    try {
      const summary = await api.purgeBiometrics();
      setResult({ faces: summary.faces, referencePhotos: summary.referencePhotos });
      setStatus("done");
      // Everything that showed faces or people's photos is now empty.
      void refreshSummary(client);
      void client.invalidateQueries({ queryKey: queryKeys.people });
      void client.invalidateQueries({ queryKey: queryKeys.review });
      void client.invalidateQueries({ queryKey: queryKeys.calibration });
      void client.invalidateQueries({ queryKey: ["export-preview"] });
    } catch (error) {
      const failure = toUserError(error);
      setErrorMessage(failure.code === "busy" ? t("errors.busy") : failure.message || t("errors.generic"));
      setStatus("error");
    } finally {
      jobs.dispatch({ type: "job-ended", job: "privacy" });
    }
  }

  return (
    <section aria-labelledby="privacy-title" className="space-y-3">
      <h3 id="privacy-title" className="text-lg font-bold">
        {t("settings.privacy.title")}
      </h3>
      <p className="text-muted">{t("settings.privacy.explain")}</p>
      <Button
        variant="danger"
        onClick={() => {
          setStatus("idle");
          setResult(null);
          setOpen(true);
        }}
      >
        <ShieldAlert aria-hidden />
        {t("settings.privacy.open")}
      </Button>
      <PurgeDialog
        open={open}
        status={status}
        result={result}
        errorMessage={errorMessage}
        onConfirm={() => void purge()}
        onClose={() => setOpen(false)}
      />
    </section>
  );
}

/** "Help": a report to send to whoever is helping. It holds no photos, names or faces. */
export function HelpSection() {
  const { t } = useTranslation();
  const [state, setState] = useState<"idle" | "saving" | "saved" | "failed">("idle");
  const [message, setMessage] = useState<string | null>(null);

  async function save() {
    setMessage(null);
    const path = await pickSaveFile(t("settings.help.pickTitle"), t("settings.help.fileName"));
    if (!path) return;
    setState("saving");
    try {
      await api.saveDiagnostics(path);
      setState("saved");
    } catch (error) {
      const failure = toUserError(error);
      setMessage(failure.code === "no_space" ? failure.message : null);
      setState("failed");
    }
  }

  return (
    <section aria-labelledby="help-title" className="space-y-3">
      <h3 id="help-title" className="text-lg font-bold">
        {t("settings.help.title")}
      </h3>
      <p className="text-muted">{t("settings.help.explain")}</p>
      <Button onClick={() => void save()} disabled={state === "saving"}>
        {state === "saving" ? <Spinner className="size-5" /> : <LifeBuoy aria-hidden />}
        {state === "saving" ? t("settings.help.saving") : t("settings.help.save")}
      </Button>
      <Reveal show={state === "saved"}>
        <Callout tone="success">{t("settings.help.saved")}</Callout>
      </Reveal>
      <Reveal show={state === "failed"}>
        <Callout tone="error">{message ?? t("settings.help.failed")}</Callout>
      </Reveal>
    </section>
  );
}
