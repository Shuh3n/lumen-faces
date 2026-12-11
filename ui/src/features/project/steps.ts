import type { ProjectSummary } from "../../api";
import type { JobState } from "../../state/job-store";

export type StepId = "people" | "photos" | "results" | "share";
export type StepStatus = "done" | "inProgress" | "todo";

export const STEP_ORDER: readonly StepId[] = ["people", "photos", "results", "share"];

export interface StepsView {
  people: StepStatus;
  photos: StepStatus;
  results: StepStatus;
  share: StepStatus;
  /** The step the person should look at now. */
  current: StepId;
  /** Faces were sorted but some still need a person to look at them. */
  resultsToCheck: boolean;
  /** An export was stopped (or interrupted) and can be continued. */
  shareUnfinished: boolean;
}

type SummaryInput = Pick<ProjectSummary, "peopleCount" | "counts" | "decisions">;
type JobInput = Pick<JobState, "activeJob" | "runState"> & Partial<Pick<JobState, "exportState">>;

/** What the share step knows about earlier exports of this project. */
export interface ShareInput {
  /** At least one export was started before. */
  hasExport: boolean;
  /** The last one stopped before every file was made. */
  unfinished: boolean;
}

const noExport: ShareInput = { hasExport: false, unfinished: false };

export function deriveSteps(summary: SummaryInput, job: JobInput, share: ShareInput = noExport): StepsView {
  const { counts, decisions } = summary;
  const processing = job.activeJob === "process" || job.runState !== "idle";
  const exporting = job.activeJob === "export" || (job.exportState ?? "idle") !== "idle";

  const people: StepStatus =
    job.activeJob === "enroll" ? "inProgress" : summary.peopleCount > 0 ? "done" : "todo";

  const waiting = counts.pending + counts.processing;
  const handled = counts.total - waiting;
  let photos: StepStatus;
  if (processing || job.activeJob === "scan") photos = "inProgress";
  else if (counts.total === 0) photos = "todo";
  else if (waiting === 0) photos = "done";
  else photos = handled > 0 ? "inProgress" : "todo";

  const decided =
    decisions.auto + decisions.review + decisions.unknown + decisions.manual + decisions.rejected;
  // Honest: "done" means nothing is left to check. Sorted-but-doubtful faces keep it open.
  const resultsToCheck = decisions.review > 0 && decided > 0 && photos !== "inProgress";
  let results: StepStatus;
  if (job.activeJob === "match") results = "inProgress";
  else if (decided === 0 || photos === "inProgress") results = "todo";
  else results = decisions.review === 0 ? "done" : "inProgress";

  // Sharing is only "done" once something was actually exported and nothing was left half way.
  // Having faces still to check does not undo it: the person may have shared what was ready.
  let shareStatus: StepStatus;
  if (exporting) shareStatus = "inProgress";
  else if (share.unfinished) shareStatus = "inProgress";
  else if (share.hasExport) shareStatus = "done";
  else shareStatus = "todo";

  return {
    people,
    photos,
    results,
    share: shareStatus,
    current: currentStep({ people, photos, results, share: shareStatus }, job, exporting),
    resultsToCheck: resultsToCheck && job.activeJob !== "match",
    shareUnfinished: share.unfinished && !exporting,
  };
}

function currentStep(status: Record<StepId, StepStatus>, job: JobInput, exporting: boolean): StepId {
  if (job.activeJob === "enroll") return "people";
  if (job.activeJob === "scan" || job.activeJob === "process" || job.runState !== "idle") return "photos";
  if (job.activeJob === "match") return "results";
  if (exporting) return "share";
  return STEP_ORDER.find((id) => status[id] !== "done") ?? "share";
}

/**
 * A step opens up once the one before it has something to build on: someone to look for, then photos
 * that were checked, then results. A project that already has the later data is never locked out.
 */
export function isStepLocked(id: StepId, summary: SummaryInput, hasExport = false): boolean {
  const { counts, decisions } = summary;
  const handled = counts.total - counts.pending - counts.processing;
  const decided =
    decisions.auto + decisions.review + decisions.unknown + decisions.manual + decisions.rejected;
  switch (id) {
    case "people":
      return false;
    case "photos":
      return summary.peopleCount === 0 && counts.total === 0;
    case "results":
      return handled <= 0 && decided === 0;
    case "share":
      return decided === 0 && !hasExport;
  }
}

/** True only while that step's job is really running (a paused run is waiting, not working). */
export function stepIsWorking(id: StepId, job: JobInput): boolean {
  switch (id) {
    case "people":
      return job.activeJob === "enroll";
    case "photos":
      return job.activeJob === "scan" || job.runState === "starting" || job.runState === "running" || job.runState === "stopping";
    case "results":
      return job.activeJob === "match";
    case "share":
      return (
        job.activeJob === "export" &&
        (job.exportState === undefined ||
          job.exportState === "starting" ||
          job.exportState === "running" ||
          job.exportState === "stopping")
      );
  }
}
