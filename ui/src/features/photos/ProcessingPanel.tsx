import { Cpu, Pause, Play, ShieldCheck, Square, Zap } from "lucide-react";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { BackupWarning, ProcessProgress, RootUnavailable, RunStateDto } from "../../api";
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
import { Callout } from "../../components/ui/callout";
import { Progress } from "../../components/ui/progress";
import { announcedPercent, formatEta, percentOf } from "../../lib/format";
import { useFocusOnMount } from "../../lib/use-focus";

export interface ProcessingPanelProps {
  runState: Exclude<RunStateDto, "idle">;
  progress: ProcessProgress | null;
  engine: "gpu" | "cpu" | null;
  fellBack: boolean;
  /** Folders that could not be reached: their photos are skipped for now. */
  unreachable?: RootUnavailable[];
  /** The safety copy could not be saved; the work goes on. */
  backupWarning?: BackupWarning | null;
  onPause: () => void;
  onResume: () => void;
  onStop: () => void;
}

export function ProcessingPanel({
  runState,
  progress,
  engine,
  fellBack,
  unreachable = [],
  backupWarning = null,
  onPause,
  onResume,
  onStop,
}: ProcessingPanelProps) {
  const { t } = useTranslation();
  const paused = runState === "paused";
  const transitioning = runState === "starting" || runState === "stopping";
  const percent = progress ? percentOf(progress.processed, progress.total) : null;
  const counts = progress
    ? t("photos.progress", { done: progress.processed, count: progress.total })
    : t("photos.starting");

  const title =
    runState === "paused"
      ? t("photos.pausedTitle")
      : runState === "stopping"
        ? t("photos.stoppingTitle")
        : runState === "starting"
          ? t("photos.starting")
          : t("photos.workingTitle");

  // The Start button that was just pressed is gone, so focus lands on this block's heading. When
  // Pause and Resume swap places, focus follows to whichever one is now showing.
  const heading = useFocusOnMount<HTMLHeadingElement>();
  const mainControl = useRef<HTMLButtonElement>(null);
  const previousState = useRef(runState);
  useEffect(() => {
    const before = previousState.current;
    previousState.current = runState;
    const swapped = (before === "running" && runState === "paused") || (before === "paused" && runState === "running");
    if (swapped) mainControl.current?.focus();
  }, [runState]);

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
          {t("photos.safeToClose")}
        </p>
        <ProgressAnnouncer percent={runState === "running" ? percent : null} />
        <div aria-live="off" className="space-y-1">
          {runState === "running" && progress ? (
            <p className="text-lg font-semibold">
              {formatEta(t, progress.etaSeconds)} · {counts}
            </p>
          ) : (
            <p className="text-lg font-semibold">{counts}</p>
          )}
          <Reveal show={paused}>
            <p className="text-muted">{t("photos.pausedHint")}</p>
          </Reveal>
          <Reveal show={runState === "stopping"}>
            <p className="text-muted">{t("photos.stoppingHint")}</p>
          </Reveal>
        </div>
        <ul className="flex flex-wrap gap-x-6 gap-y-1 text-muted">
          {engine && (
            <li className="inline-flex items-center gap-1.5">
              {engine === "gpu" ? <Zap className="size-4" aria-hidden /> : <Cpu className="size-4" aria-hidden />}
              {t(`photos.engine.${engine}`)}
            </li>
          )}
          {progress && progress.failed > 0 && <li>{t("photos.problemsSoFar", { count: progress.failed })}</li>}
        </ul>
      </div>

      <Reveal show={fellBack}>
        <Callout tone="info">{t("photos.fallback")}</Callout>
      </Reveal>
      <Reveal show={unreachable.length > 0}>
        <Callout tone="warn">{t("photos.unreachable", { names: unreachable.map((root) => root.label).join(", ") })}</Callout>
      </Reveal>
      <Reveal show={Boolean(backupWarning)}>
        {backupWarning && (
          <Callout tone="warn">
            {backupWarning.code === "no_space" ? t("photos.backupWarning.noSpace") : t("photos.backupWarning.other")}
          </Callout>
        )}
      </Reveal>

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
            <Button variant="ghost" disabled={runState === "stopping"}>
              <Square aria-hidden />
              {t("photos.stop")}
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
            <AlertDialogTitle>{t("photos.stopConfirm.title")}</AlertDialogTitle>
            <AlertDialogDescription>{t("photos.stopConfirm.body")}</AlertDialogDescription>
            <AlertDialogFooter>
              <AlertDialogAction
                onClick={() => {
                  stopConfirmed.current = true;
                  onStop();
                }}
              >
                {t("photos.stopConfirm.confirm")}
              </AlertDialogAction>
              <AlertDialogCancel>{t("photos.stopConfirm.keepGoing")}</AlertDialogCancel>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </div>
    </div>
  );
}

/**
 * A polite screen-reader message that changes only every 10%, so people hear "40% of the photos
 * checked" a handful of times instead of on every tick. Invisible on screen.
 */
export function ProgressAnnouncer({ percent }: { percent: number | null }) {
  const { t } = useTranslation();
  const step = announcedPercent(percent);
  return (
    <p role="status" aria-live="polite" className="sr-only">
      {step !== null && step > 0 ? t("photos.announce", { percent: step }) : ""}
    </p>
  );
}
