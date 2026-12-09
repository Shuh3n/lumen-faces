import { CheckCircle2, FolderPlus, ScanSearch } from "lucide-react";
import { useTranslation } from "react-i18next";

import type {
  PhotoCounts,
  ProcessFinished,
  ProcessProgress,
  RootInfo,
  RunStateDto,
  ScanFinished,
  ScanProgress,
} from "../../api";
import { ErrorBanner } from "../../components/error-banner";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { Progress } from "../../components/ui/progress";
import type { UserError } from "../../lib/errors";
import { ProblemPhotos } from "./ProblemPhotos";
import { ProcessingPanel } from "./ProcessingPanel";
import { RootList } from "./RootList";

export interface PhotosStepViewProps {
  roots: RootInfo[];
  counts: PhotoCounts;
  peopleCount: number;
  /** Another job (people or results) holds the single job slot. */
  busy: boolean;
  isScanning: boolean;
  scan: ScanProgress | null;
  scanResult: ScanFinished | null;
  runState: RunStateDto;
  progress: ProcessProgress | null;
  engine: "gpu" | "cpu" | null;
  fellBack: boolean;
  processResult: ProcessFinished | null;
  error: UserError | null;
  onAddFolder: () => void;
  onRemapRoot: (id: number) => void;
  onStart: () => void;
  onPause: () => void;
  onResume: () => void;
  onStop: () => void;
  onRescan: () => void;
  /** Repeats whatever failed. */
  onRetry: () => void;
  onDismissError: () => void;
}

export function PhotosStepView(props: PhotosStepViewProps) {
  const { t } = useTranslation();
  const { counts, runState, error } = props;
  const running = runState !== "idle";
  const waiting = counts.pending + counts.processing;
  const handled = counts.total - waiting;
  const allChecked = counts.total > 0 && waiting === 0;
  const locked = props.busy || running || props.isScanning;

  return (
    <div className="space-y-6">
      {!running && (
        <div className="space-y-2">
          <h3 className="text-lg font-bold">{t("photos.heading")}</h3>
          <p>{t("photos.explain")}</p>
        </div>
      )}

      {error && (
        <ErrorBanner
          error={error}
          actionLabel={error.code === "busy" ? undefined : t("common.retry")}
          onAction={props.onRetry}
          onDismiss={props.onDismissError}
        />
      )}

      {running ? (
        <ProcessingPanel
          runState={runState}
          progress={props.progress}
          engine={props.engine}
          fellBack={props.fellBack}
          onPause={props.onPause}
          onResume={props.onResume}
          onStop={props.onStop}
        />
      ) : (
        <>
          {props.isScanning && <ScanProgressView scan={props.scan} />}

          {!props.isScanning && props.peopleCount === 0 && counts.total > 0 && waiting > 0 && (
            <Callout tone="info">{t("photos.tipPeopleFirst")}</Callout>
          )}

          <RootList roots={props.roots} disabled={locked} onRemap={props.onRemapRoot} />

          {props.scanResult && !props.isScanning && <ScanSummary result={props.scanResult} />}

          {counts.total > 0 && <p className="text-muted">{t("photos.inProject", { count: counts.total })}</p>}

          <div className="space-y-3">
            {waiting > 0 && !props.isScanning && (
              <>
                <Button size="lg" variant="primary" onClick={props.onStart} disabled={locked} className="w-full sm:w-auto">
                  <ScanSearch aria-hidden />
                  {handled > 0 ? t("photos.continue") : t("photos.find")}
                </Button>
                <p className="text-muted">{t("photos.findHint")}</p>
              </>
            )}
            {allChecked && !props.isScanning && (
              <Callout tone="success">
                {props.processResult?.stoppedEarly ? t("photos.stoppedEarly") : t("photos.allDone")}
              </Callout>
            )}
            {!props.isScanning && (
              <Button
                size={counts.total === 0 ? "lg" : "default"}
                variant={counts.total === 0 ? "primary" : "secondary"}
                onClick={props.onAddFolder}
                disabled={locked}
                className={counts.total === 0 ? "w-full sm:w-auto" : undefined}
              >
                <FolderPlus aria-hidden />
                {props.roots.length === 0 ? t("photos.add") : t("photos.addAnother")}
              </Button>
            )}
            {props.busy && <p className="text-muted">{t("errors.busy")}</p>}
          </div>

          <ProblemPhotos counts={counts} onRescan={props.onRescan} disabled={locked} />
        </>
      )}
    </div>
  );
}

function ScanProgressView({ scan }: { scan: ScanProgress | null }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2" aria-live="polite">
      <Progress value={null} label={t("photos.scanning", { found: scan?.found ?? 0 })} />
      <p className="font-semibold">{t("photos.scanning", { found: scan?.found ?? 0 })}</p>
    </div>
  );
}

function ScanSummary({ result }: { result: ScanFinished }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2">
      <p className="flex items-center gap-2 font-semibold text-success-ink">
        <CheckCircle2 className="size-6" aria-hidden />
        {result.inserted > 0 ? t("photos.scanDone", { count: result.inserted }) : t("photos.scanNothingNew")}
      </p>
      {result.unavailableRoots.length > 0 && (
        <Callout tone="warn">{t("photos.scanUnavailable", { names: result.unavailableRoots.join(", ") })}</Callout>
      )}
    </div>
  );
}
