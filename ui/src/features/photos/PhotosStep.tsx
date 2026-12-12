import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { api, listenFileDrops, pickFolder, type ProjectSummary } from "../../api";
import { toUserError, type UserError } from "../../lib/errors";
import { useJobStore } from "../../state/job-store";
import { refreshSummary } from "../../state/queries";
import { engineOptionsFor, useSettingsStore } from "../../state/settings-store";
import { PhotosStepView } from "./PhotosStepView";

const ARCHIVE = /\.(zip|rar|7z|tar|gz|tgz|bz2)$/i;
const IMAGE = /\.(jpe?g|png|heic|heif|webp|gif|bmp|tiff?|raw|cr2|nef|arw|dng)$/i;

interface PhotosStepProps {
  summary: ProjectSummary;
  /** Opens step 1 (people). */
  onGoToPeople: () => void;
  /** Opens step 3 (results). */
  onNext: () => void;
}

export function PhotosStep({ summary, onGoToPeople, onNext }: PhotosStepProps) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const job = useJobStore();
  const engine = useSettingsStore((s) => s.engine);
  const lowPower = useSettingsStore((s) => s.lowPower);
  const [commandError, setCommandError] = useState<UserError | null>(null);
  const lastAttempt = useRef<(() => void) | null>(null);

  const scanning = job.activeJob === "scan";
  const jobError =
    job.error && (job.error.job === "scan" || job.error.job === "process") ? job.error.error : null;
  // Pause/resume/stop only exist while a run does; any other job blocks this step.
  const busyOther = job.activeJob === "enroll" || job.activeJob === "match" || job.activeJob === "export";

  /** Runs a command that starts or controls a job; failures become a sentence, never a crash. */
  async function attempt(action: () => Promise<unknown>, startedJob?: "scan" | "process") {
    lastAttempt.current = () => void attempt(action, startedJob);
    setCommandError(null);
    if (startedJob) job.dispatch({ type: "job-started", job: startedJob });
    try {
      await action();
    } catch (error) {
      if (startedJob) job.dispatch({ type: "job-ended", job: startedJob });
      if (startedJob === "process") job.dispatch({ type: "process-state", payload: { state: "idle" } });
      setCommandError(toUserError(error));
      void refreshSummary(client);
    }
  }

  const addFolder = async () => {
    const folder = await pickFolder(t("photos.pickTitle"));
    if (!folder) return;
    await attempt(async () => {
      await api.addRoot(folder);
      await refreshSummary(client);
      await api.scan();
    }, "scan");
  };

  // A folder dropped on the window is added like a chosen one. Compressed files are explained, not opened.
  const blocked = busyOther || job.runState !== "idle" || scanning;
  const [dropping, setDropping] = useState(false);
  const onDrop = useRef<(paths: string[]) => void>(() => {});
  onDrop.current = (paths) => {
    if (blocked) return;
    const usable = paths.filter((p) => !ARCHIVE.test(p) && !IMAGE.test(p));
    if (usable.length === 0) {
      const message = paths.some((p) => ARCHIVE.test(p)) ? t("photos.drop.archive") : t("photos.drop.files");
      setCommandError({ code: "drop", message });
      return;
    }
    void attempt(async () => {
      let added = 0;
      let failure: unknown;
      for (const folder of usable) {
        try {
          await api.addRoot(folder);
          added += 1;
        } catch (error) {
          failure = error;
        }
      }
      if (added === 0) throw failure;
      await refreshSummary(client);
      await api.scan();
    }, "scan");
  };
  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    listenFileDrops({ onHover: setDropping, onDrop: (paths) => onDrop.current(paths) })
      .then((unlisten) => {
        if (cancelled) unlisten();
        else stop = unlisten;
      })
      .catch(() => {
        // No drag and drop here: the button still works.
      });
    return () => {
      cancelled = true;
      stop?.();
      setDropping(false);
    };
  }, []);

  const start = () => void attempt(() => api.startProcessing(engineOptionsFor(engine, lowPower)), "process");
  const rescan = () => void attempt(() => api.scan(), "scan");

  const remap = async (id: number) => {
    const folder = await pickFolder(t("photos.remapTitle"));
    if (!folder) return;
    await attempt(async () => {
      await api.remapRoot(id, folder);
      await refreshSummary(client);
      await api.scan();
    }, "scan");
  };

  const removeRoot = (id: number) =>
    void attempt(async () => {
      await api.removeRoot(id);
      await refreshSummary(client);
    });

  return (
    <PhotosStepView
      roots={summary.roots}
      counts={summary.counts}
      peopleCount={summary.peopleCount}
      busy={busyOther}
      busyJob={job.activeJob}
      isScanning={scanning}
      scan={job.scan}
      scanResult={job.scanResult}
      runState={job.runState}
      progress={job.process}
      engine={job.engine}
      fellBack={job.fellBack}
      unreachable={job.unreachable}
      backupWarning={job.backupWarning}
      processResult={job.processResult}
      error={commandError ?? jobError}
      onGoToPeople={onGoToPeople}
      onNext={onNext}
      dropping={dropping}
      onAddFolder={() => void addFolder()}
      onRemapRoot={(id) => void remap(id)}
      onRemoveRoot={removeRoot}
      onStart={start}
      onPause={() => void attempt(() => api.pauseProcessing())}
      onResume={() => void attempt(() => api.resumeProcessing())}
      onStop={() => void attempt(() => api.stopProcessing())}
      onRescan={rescan}
      onRetry={commandError ? (lastAttempt.current ?? rescan) : job.error?.job === "process" ? start : rescan}
      onDismissError={() => {
        setCommandError(null);
        job.dispatch({ type: "dismiss-error" });
      }}
    />
  );
}
