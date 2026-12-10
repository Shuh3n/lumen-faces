import { Pause, Play, ShieldCheck, Square } from "lucide-react";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { ExportProgress, RunStateDto } from "../../api";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "../../components/ui/alert-dialog";
import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Progress } from "../../components/ui/progress";
import { announcedPercent, formatEta } from "../../lib/format";
import { useFocusOnMount } from "../../lib/use-focus";
import { exportPercent } from "./share-logic";

export interface ExportPanelProps {
  state: Exclude<RunStateDto, "idle">;
  progress: ExportProgress | null;
  onPause: () => void;
  onResume: () => void;
  onStop: () => void;
}

/** The export while it runs: the same calm, honest progress as the search for people. */
export function ExportPanel({ state, progress, onPause, onResume, onStop }: ExportPanelProps) {
  const { t } = useTranslation();
  const paused = state === "paused";
  const transitioning = state === "starting" || state === "stopping";
  const percent = exportPercent(progress);
  const counts = progress
    ? t("share.working.progress", { done: progress.done, count: progress.total })
    : t("share.working.starting");

  const title =
    state === "paused"
      ? t("share.working.pausedTitle")
      : state === "stopping"
        ? t("share.working.stoppingTitle")
        : state === "starting"
          ? t("share.working.starting")
          : t("share.working.title");

  // The button that started this is gone, so focus lands on this heading. When Pause and Resume
  // swap places, focus follows to whichever one is now showing.
  const heading = useFocusOnMount<HTMLHeadingElement>();
  const mainControl = useRef<HTMLButtonElement>(null);
  const previousState = useRef(state);
  useEffect(() => {
    const before = previousState.current;
    previousState.current = state;
    const swapped = (before === "running" && state === "paused") || (before === "paused" && state === "running");
    if (swapped) mainControl.current?.focus();
  }, [state]);

  // Confirming "stop" closes the dialog and disables its trigger: send focus to the heading instead
  // of letting it fall back to a disabled button.
  const stopConfirmed = useRef(false);

  return (
    <div className="space-y-5">
      <div className="space-y-3">
        <div className="flex items-baseline justify-between gap-4">
          <h3 ref={heading} tabIndex={-1} className="text-lg font-bold">
            {title}
          </h3>
          {percent !== null && <span className="text-2xl font-bold tabular-nums">{percent}%</span>}
        </div>
        <Progress value={percent} label={title} valueText={counts} paused={paused} />
        <p className="flex items-start gap-2 text-lg font-semibold">
          <ShieldCheck className="mt-0.5 size-6 shrink-0 text-success" aria-hidden />
          {t("share.working.safeToClose")}
        </p>
        <ExportAnnouncer percent={state === "running" ? percent : null} />
        <div aria-live="off" className="space-y-1">
          {state === "running" && progress ? (
            <p className="text-lg font-semibold">
              {formatEta(t, progress.etaSeconds)} · {counts}
            </p>
          ) : (
            <p className="text-lg font-semibold">{counts}</p>
          )}
          <Reveal show={state === "running" && Boolean(progress?.personName)}>
            <p className="text-muted">{t("share.working.current", { name: progress?.personName ?? "" })}</p>
          </Reveal>
          <Reveal show={paused}>
            <p className="text-muted">{t("share.working.pausedHint")}</p>
          </Reveal>
          <Reveal show={state === "stopping"}>
            <p className="text-muted">{t("share.working.stoppingHint")}</p>
          </Reveal>
        </div>
        <Reveal show={Boolean(progress && progress.failed > 0)}>
          <p className="text-muted">{t("share.working.problemsSoFar", { count: progress?.failed ?? 0 })}</p>
        </Reveal>
      </div>

      <div className="flex flex-wrap items-center gap-3">
        {paused ? (
          <Button ref={mainControl} variant="primary" size="lg" onClick={onResume}>
            <Play aria-hidden />
            {t("photos.resume")}
          </Button>
        ) : (
          <Button ref={mainControl} variant="primary" size="lg" onClick={onPause} disabled={transitioning}>
            <Pause aria-hidden />
            {t("photos.pause")}
          </Button>
        )}

        <AlertDialog>
          <AlertDialogTrigger asChild>
            <Button variant="ghost" disabled={state === "stopping"}>
              <Square aria-hidden />
              {t("share.working.stop")}
            </Button>
          </AlertDialogTrigger>
          <AlertDialogContent
            onCloseAutoFocus={(event) => {
              if (!stopConfirmed.current) return;
              stopConfirmed.current = false;
              event.preventDefault();
              heading.current?.focus();
            }}
          >
            <AlertDialogTitle>{t("share.working.stopConfirm.title")}</AlertDialogTitle>
            <AlertDialogDescription>{t("share.working.stopConfirm.body")}</AlertDialogDescription>
            <AlertDialogFooter>
              <AlertDialogAction
                onClick={() => {
                  stopConfirmed.current = true;
                  onStop();
                }}
              >
                {t("share.working.stopConfirm.confirm")}
              </AlertDialogAction>
              <AlertDialogCancel>{t("share.working.stopConfirm.keepGoing")}</AlertDialogCancel>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </div>
    </div>
  );
}

/** A polite message that changes only every 10%, so a screen reader is not read every tick. */
function ExportAnnouncer({ percent }: { percent: number | null }) {
  const { t } = useTranslation();
  const step = announcedPercent(percent);
  return (
    <p role="status" aria-live="polite" className="sr-only">
      {step !== null && step > 0 ? t("share.working.announce", { percent: step }) : ""}
    </p>
  );
}
