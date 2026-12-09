import { Cpu, Pause, Play, ShieldCheck, Square, Zap } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { ProcessProgress, RunStateDto } from "../../api";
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
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { Progress } from "../../components/ui/progress";
import { formatEta, formatRate, percentOf } from "../../lib/format";

export interface ProcessingPanelProps {
  runState: Exclude<RunStateDto, "idle">;
  progress: ProcessProgress | null;
  engine: "gpu" | "cpu" | null;
  fellBack: boolean;
  onPause: () => void;
  onResume: () => void;
  onStop: () => void;
}

export function ProcessingPanel({
  runState,
  progress,
  engine,
  fellBack,
  onPause,
  onResume,
  onStop,
}: ProcessingPanelProps) {
  const { t, i18n } = useTranslation();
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

  return (
    <div className="space-y-5">
      <div className="space-y-3">
        <div className="flex items-baseline justify-between gap-4">
          <h3 className="text-lg font-bold">{title}</h3>
          {percent !== null && <span className="text-2xl font-bold tabular-nums">{percent}%</span>}
        </div>
        <Progress value={percent} label={title} valueText={counts} paused={paused} />
        <div aria-live="off" className="space-y-1">
          {runState === "running" && progress ? (
            <p className="text-lg font-semibold">
              {formatEta(t, progress.etaSeconds)} · {counts}
            </p>
          ) : (
            <p className="text-lg font-semibold">{counts}</p>
          )}
          {paused && <p className="text-muted">{t("photos.pausedHint")}</p>}
          {runState === "stopping" && <p className="text-muted">{t("photos.stoppingHint")}</p>}
        </div>
        <ul className="flex flex-wrap gap-x-6 gap-y-1 text-muted">
          {progress?.photosPerSecond != null && progress.photosPerSecond > 0 && (
            <li>{t("photos.speed", { rate: formatRate(progress.photosPerSecond, i18n.language) })}</li>
          )}
          {engine && (
            <li className="inline-flex items-center gap-1.5">
              {engine === "gpu" ? <Zap className="size-4" aria-hidden /> : <Cpu className="size-4" aria-hidden />}
              {t(`photos.engine.${engine}`)}
            </li>
          )}
          {progress && progress.failed > 0 && <li>{t("photos.problemsSoFar", { count: progress.failed })}</li>}
        </ul>
      </div>

      {fellBack && <Callout tone="info">{t("photos.fallback")}</Callout>}

      <div className="flex flex-wrap gap-3">
        {paused ? (
          <Button variant="primary" size="lg" onClick={onResume}>
            <Play aria-hidden />
            {t("photos.resume")}
          </Button>
        ) : (
          <Button variant="secondary" size="lg" onClick={onPause} disabled={transitioning}>
            <Pause aria-hidden />
            {t("photos.pause")}
          </Button>
        )}

        <AlertDialog>
          <AlertDialogTrigger asChild>
            <Button variant="secondary" size="lg" disabled={runState === "stopping"}>
              <Square aria-hidden />
              {t("photos.stop")}
            </Button>
          </AlertDialogTrigger>
          <AlertDialogContent>
            <AlertDialogTitle>{t("photos.stopConfirm.title")}</AlertDialogTitle>
            <AlertDialogDescription>{t("photos.stopConfirm.body")}</AlertDialogDescription>
            <AlertDialogFooter>
              <AlertDialogAction onClick={onStop}>{t("photos.stopConfirm.confirm")}</AlertDialogAction>
              <AlertDialogCancel>{t("photos.stopConfirm.keepGoing")}</AlertDialogCancel>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </div>

      <p className="flex items-start gap-2 text-muted">
        <ShieldCheck className="mt-0.5 size-5 shrink-0" aria-hidden />
        {t("photos.safeToClose")}
      </p>
    </div>
  );
}
