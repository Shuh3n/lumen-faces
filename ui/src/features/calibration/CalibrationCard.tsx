import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { api, ApiError } from "../../api";
import { BusyNote } from "../../components/busy-note";
import { ErrorBanner } from "../../components/error-banner";
import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { Spinner } from "../../components/ui/spinner";
import { toUserError, type UserError } from "../../lib/errors";
import { useJobStore } from "../../state/job-store";
import { queryKeys, refreshSummary } from "../../state/queries";
import { type CardState, cardState } from "./card-state";

export interface CalibrationCardViewProps {
  state: CardState;
  /** Lumen is sorting the faces again. */
  working: boolean;
  /** Another job holds the single job slot. */
  busy: boolean;
  busyJob?: Parameters<typeof BusyNote>[0]["job"];
  /** What just happened, in words. */
  done: "applied" | "restored" | null;
  error: UserError | null;
  onApply: () => void;
  onRestore: () => void;
  onDismissError: () => void;
}

/** "Lumen can adjust itself with your answers", in plain words: stricter or more flexible. */
export function CalibrationCardView({
  state,
  working,
  busy,
  busyJob,
  done,
  error,
  onApply,
  onRestore,
  onDismissError,
}: CalibrationCardViewProps) {
  const { t } = useTranslation();

  // Not enough answers to learn from: only a hint, no card.
  if (state.kind === "need-more") return <p className="text-muted">{t("calibration.needMore", { count: state.count })}</p>;
  if (state.kind === "keep-going") return <p className="text-muted">{t("calibration.keepGoing")}</p>;

  const idle = !working && !busy;
  return (
    <section aria-labelledby="calibration-title" className="space-y-3 rounded-md border-2 border-border p-4">
      <h3 id="calibration-title" className="text-lg font-bold">
        {t("calibration.title")}
      </h3>
      <p>{state.customized ? t("calibration.usingAdjusted") : t("calibration.usingStandard")}</p>
      <p>{t(`calibration.${state.change}`)}</p>

      <Reveal show={Boolean(error)}>{error && <ErrorBanner error={error} onDismiss={onDismissError} />}</Reveal>
      <Reveal show={working}>
        <p className="flex items-center gap-2 font-semibold" role="status">
          <Spinner className="size-5" />
          {t("calibration.working")}
        </p>
      </Reveal>
      <Reveal show={Boolean(done) && !working}>
        <Callout tone="success">{t(done === "applied" ? "calibration.applied" : "calibration.restored")}</Callout>
      </Reveal>

      <div className="flex flex-wrap gap-3">
        {state.change !== "same" && (
          <Button variant="primary" disabled={!idle} onClick={onApply}>
            {t("calibration.apply")}
          </Button>
        )}
        {state.customized && (
          <Button disabled={!idle} onClick={onRestore}>
            {t("calibration.restore")}
          </Button>
        )}
      </div>
      <Reveal show={state.change !== "same"}>
        <p className="text-muted">{t("calibration.applyHelp")}</p>
      </Reveal>
      <Reveal show={busy && !working}>
        <BusyNote job={busyJob} />
      </Reveal>
    </section>
  );
}

/** Reads what Lumen could learn and applies it; sorting the faces again takes the job slot. */
export function CalibrationCard() {
  const client = useQueryClient();
  const activeJob = useJobStore((s) => s.activeJob);
  const calibration = useQuery({ queryKey: queryKeys.calibration, queryFn: api.calibrationSuggestion, retry: false });
  const [working, setWorking] = useState(false);
  const [done, setDone] = useState<"applied" | "restored" | null>(null);
  const [error, setError] = useState<UserError | null>(null);

  async function run(kind: "applied" | "restored") {
    const { dispatch } = useJobStore.getState();
    setError(null);
    setDone(null);
    setWorking(true);
    dispatch({ type: "job-started", job: "match" });
    try {
      await (kind === "applied" ? api.applyCalibration() : api.resetCalibration());
      setDone(kind);
    } catch (failure) {
      setError(failure instanceof ApiError ? toUserError(failure) : { code: "unknown", message: "" });
    } finally {
      dispatch({ type: "job-ended", job: "match" });
      setWorking(false);
      // The faces were sorted again: counts, the queue and the people all changed.
      void client.invalidateQueries({ queryKey: queryKeys.calibration });
      void client.invalidateQueries({ queryKey: queryKeys.review });
      void client.invalidateQueries({ queryKey: queryKeys.people });
      void refreshSummary(client);
    }
  }

  if (calibration.isPending) return null;
  if (calibration.isError) {
    return <ErrorBanner error={toUserError(calibration.error)} actionLabel={undefined} />;
  }
  return (
    <CalibrationCardView
      state={cardState(calibration.data)}
      working={working}
      busy={activeJob !== null && !working}
      busyJob={activeJob}
      done={done}
      error={error}
      onApply={() => void run("applied")}
      onRestore={() => void run("restored")}
      onDismissError={() => setError(null)}
    />
  );
}
