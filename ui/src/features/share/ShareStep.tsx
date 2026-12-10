import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { api, type ExportOptionsDto, pickFolder, type ProjectSummary } from "../../api";
import { toUserError, type UserError } from "../../lib/errors";
import { useJobStore } from "../../state/job-store";
import { queryKeys, useLastExport } from "../../state/queries";
import { useShareStore } from "../../state/share-store";
import { type PreviewState, ShareStepView } from "./ShareStepView";
import { choicesFromOptions, defaultChoices, toOptions } from "./share-logic";

interface ShareStepProps {
  summary: ProjectSummary;
  /** Opens the review of the faces that are not sure yet. */
  onReview: () => void;
}

export function ShareStep({ summary, onReview }: ShareStepProps) {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const job = useJobStore();
  const last = useLastExport();
  const stored = useShareStore((s) => s.choices);
  const setChoices = useShareStore((s) => s.setChoices);
  const [commandError, setCommandError] = useState<UserError | null>(null);
  const lastAttempt = useRef<(() => void) | null>(null);

  // What was ticked, else what the last export used, else the defaults.
  const choices = stored ?? (last.data ? choicesFromOptions(last.data.options, summary.name) : defaultChoices(summary.name));
  const exporting = job.exportState !== "idle";

  // Who gets how many photos only depends on the person asked for and on the answers given so far.
  const personId = choices.person?.id ?? null;
  const includeUnidentified = choices.includeUnidentified;
  const previewQuery = useQuery({
    queryKey: queryKeys.exportPreview({ personId, includeUnidentified, decisions: summary.decisions, language: i18n.language }),
    queryFn: () => api.exportPreview(toOptions({ ...choices, folders: true }, i18n.language)),
    retry: false,
    enabled: !exporting && job.exportResult === null,
    staleTime: 0,
  });
  const preview: PreviewState = previewQuery.data
    ? { status: "ready", data: previewQuery.data }
    : previewQuery.isError
      ? { status: "error", error: toUserError(previewQuery.error) }
      : { status: "loading" };

  /** Runs a command; a failure becomes a sentence, never a crash. */
  async function attempt(action: () => Promise<unknown>, startsExport = false) {
    lastAttempt.current = () => void attempt(action, startsExport);
    setCommandError(null);
    if (startsExport) job.dispatch({ type: "job-started", job: "export" });
    try {
      await action();
    } catch (error) {
      if (startsExport) {
        job.dispatch({ type: "job-ended", job: "export" });
        job.dispatch({ type: "export-state", payload: { state: "idle" } });
      }
      setCommandError(toUserError(error));
      void client.invalidateQueries({ queryKey: queryKeys.lastExport });
    }
  }

  const begin = (outDir: string, options: ExportOptionsDto) => attempt(() => api.startExport(outDir, options), true);

  async function choose() {
    const folder = await pickFolder(t("share.pickTitle"));
    if (!folder) return;
    await begin(folder, toOptions(choices, i18n.language));
  }

  const jobError = job.error?.job === "export" ? job.error.error : null;

  return (
    <ShareStepView
      choices={choices}
      onChoicesChange={setChoices}
      preview={preview}
      last={last.data}
      exportState={job.exportState}
      progress={job.exportProgress}
      result={job.exportResult}
      busy={job.activeJob !== null && job.activeJob !== "export"}
      busyJob={job.activeJob}
      error={commandError ?? jobError}
      onChoose={() => void choose()}
      onContinue={() => {
        const target = job.exportResult ?? last.data;
        if (target && last.data) void begin(target.outDir, last.data.options);
      }}
      onRetryFailed={() => {
        if (job.exportResult && last.data) void begin(job.exportResult.outDir, last.data.options);
      }}
      onPause={() => void attempt(() => api.pauseExport())}
      onResume={() => void attempt(() => api.resumeExport())}
      onStop={() => void attempt(() => api.stopExport())}
      onOpenFolder={(path) => void attempt(() => api.openFolder(path))}
      onNewExport={() => job.dispatch({ type: "dismiss-export-result" })}
      onReview={onReview}
      onDismissError={() => {
        setCommandError(null);
        job.dispatch({ type: "dismiss-error" });
      }}
      onRetry={() => {
        if (commandError && lastAttempt.current) lastAttempt.current();
        else void previewQuery.refetch();
      }}
    />
  );
}
