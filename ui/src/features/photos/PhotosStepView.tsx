import { ArrowRight, CheckCircle2, FolderPlus, FolderUp, ScanSearch, Users } from "lucide-react";
import { useTranslation } from "react-i18next";

import type {
  BackupWarning,
  JobKind,
  PhotoCounts,
  ProcessFinished,
  ProcessProgress,
  RootInfo,
  RootUnavailable,
  RunStateDto,
  ScanFinished,
  ScanProgress,
} from "../../api";
import { BusyNote } from "../../components/busy-note";
import { ErrorBanner } from "../../components/error-banner";
import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { Progress } from "../../components/ui/progress";
import type { UserError } from "../../lib/errors";
import { cn } from "../../lib/utils";
import { ProblemPhotos } from "./ProblemPhotos";
import { ProcessingPanel } from "./ProcessingPanel";
import { RootList } from "./RootList";
import { WaitingNotice } from "./WaitingNotice";

export interface PhotosStepViewProps {
  roots: RootInfo[];
  counts: PhotoCounts;
  peopleCount: number;
  /** Another job (people or results) holds the single job slot. */
  busy: boolean;
  /** Which job it is, so the note can name it. */
  busyJob?: JobKind | null;
  isScanning: boolean;
  scan: ScanProgress | null;
  scanResult: ScanFinished | null;
  runState: RunStateDto;
  progress: ProcessProgress | null;
  engine: "gpu" | "cpu" | null;
  fellBack: boolean;
  /** Folders that could not be reached during the current run. */
  unreachable?: RootUnavailable[];
  /** The safety copy could not be saved during the current run. */
  backupWarning?: BackupWarning | null;
  processResult: ProcessFinished | null;
  error: UserError | null;
  /** Opens step 1, for when nobody has been added yet. */
  onGoToPeople: () => void;
  /** Opens step 3 (results). Offered once every photo is checked. */
  onNext: () => void;
  /** A folder is being dragged over the window. */
  dropping?: boolean;
  onAddFolder: () => void;
  onRemapRoot: (id: number) => void;
  onRemoveRoot: (id: number) => void;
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
  // Photos that wait for a drive, as long as that drive is still missing.
  const waitingRoots = (props.processResult?.waiting ?? []).filter((w) =>
    props.roots.some((root) => root.id === w.rootId && !root.available),
  );

  return (
    <div className="space-y-6">
      <Reveal show={!running}>
        <div className="space-y-2">
          <h3 className="text-lg font-bold">{t("photos.heading")}</h3>
          <p>{t("photos.explain")}</p>
          <p className="text-muted">{t("photos.formats")}</p>
        </div>
      </Reveal>

      <Reveal show={Boolean(error)}>
        {error && (
          <ErrorBanner
            error={error}
            actionLabel={error.code === "busy" ? undefined : t("common.retry")}
            onAction={props.onRetry}
            onDismiss={props.onDismissError}
          />
        )}
      </Reveal>

      {running ? (
        <ProcessingPanel
          runState={runState}
          progress={props.progress}
          engine={props.engine}
          fellBack={props.fellBack}
          unreachable={props.unreachable}
          backupWarning={props.backupWarning}
          onPause={props.onPause}
          onResume={props.onResume}
          onStop={props.onStop}
        />
      ) : (
        <>
          <Reveal show={props.isScanning}>
            <ScanProgressView scan={props.scan} />
          </Reveal>

          <RootList roots={props.roots} disabled={locked} onRemap={props.onRemapRoot} onRemove={props.onRemoveRoot} />

          <WaitingNotice
            waiting={waitingRoots}
            disabled={locked}
            onRemap={props.onRemapRoot}
            onLookAgain={props.onRescan}
          />

          <Reveal show={Boolean(props.scanResult) && !props.isScanning}>
            {props.scanResult && <ScanSummary result={props.scanResult} />}
          </Reveal>

          <Reveal show={counts.total > 0}>
            <p className="text-muted">{t("photos.inProject", { count: counts.total })}</p>
          </Reveal>

          <div className="space-y-3">
            {/* Searching without anyone to look for would be pointless: send them to step 1 instead. */}
            <Reveal show={waiting > 0 && !props.isScanning && props.peopleCount === 0}>
              <Button size="lg" variant="primary" onClick={props.onGoToPeople} className="w-full sm:w-auto">
                <Users aria-hidden />
                {t("photos.firstAddPeople")}
              </Button>
            </Reveal>
            <Reveal show={waiting > 0 && !props.isScanning && props.peopleCount > 0}>
              <div className="space-y-3">
                <Button size="lg" variant="primary" onClick={props.onStart} disabled={locked} className="w-full sm:w-auto">
                  <ScanSearch aria-hidden />
                  {handled > 0 ? t("photos.continue") : t("photos.find")}
                </Button>
                <p className="text-muted">{t("photos.findHint")}</p>
              </div>
            </Reveal>
            <Reveal show={allChecked && !props.isScanning}>
              <Callout tone="success">
                {props.processResult?.stoppedEarly ? t("photos.stoppedEarly") : t("photos.allDone")}
              </Callout>
            </Reveal>
            <Reveal show={!props.isScanning}>
              <div
                className={cn(
                  "space-y-3 rounded-md border-2 border-dashed p-5 text-center transition-interactive",
                  props.dropping && !locked ? "border-primary bg-primary-soft" : "border-border-strong bg-sunken",
                )}
              >
                <FolderUp className="mx-auto size-8 text-primary" aria-hidden />
                <p className="font-semibold">
                  {props.dropping && !locked ? t("photos.drop.hover") : t("photos.drop.title")}
                </p>
                <p className="text-muted">{t("photos.drop.or")}</p>
                <Button
                  size={counts.total === 0 ? "lg" : "default"}
                  variant={counts.total === 0 ? "primary" : "secondary"}
                  onClick={props.onAddFolder}
                  disabled={locked}
                >
                  <FolderPlus aria-hidden />
                  {props.roots.length === 0 ? t("photos.add") : t("photos.addAnother")}
                </Button>
              </div>
            </Reveal>
            <Reveal show={props.busy}>
              <BusyNote job={props.busyJob} />
            </Reveal>
          </div>

          <ProblemPhotos
            counts={counts}
            notes={props.scanResult ? { duplicates: props.scanResult.duplicates, stale: props.scanResult.stale } : undefined}
            onRescan={props.onRescan}
            disabled={locked}
          />

          <Reveal show={allChecked && !props.isScanning}>
            <Button size="lg" variant="primary" onClick={props.onNext} className="w-full sm:w-auto">
              {t("steps.next.results")}
              <ArrowRight aria-hidden />
            </Button>
          </Reveal>
        </>
      )}
    </div>
  );
}

function ScanProgressView({ scan }: { scan: ScanProgress | null }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2" aria-live="polite">
      {/* The label is static; the live count below is the only text that changes, so a screen reader hears it once. */}
      <Progress value={null} label={t("photos.scanningLabel")} />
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
      <Reveal show={result.unavailableRoots.length > 0}>
        <Callout tone="warn">{t("photos.scanUnavailable", { names: result.unavailableRoots.join(", ") })}</Callout>
      </Reveal>
    </div>
  );
}
