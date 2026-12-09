import type { ProjectSummary } from "../../api";
import type { JobState } from "../../state/job-store";

export type StepId = "people" | "photos" | "results";
export type StepStatus = "done" | "inProgress" | "todo";

export const STEP_ORDER: readonly StepId[] = ["people", "photos", "results"];

export interface StepsView {
  people: StepStatus;
  photos: StepStatus;
  results: StepStatus;
  /** The step the person should look at now. */
  current: StepId;
  /** Faces were sorted but some still need a person to look at them. */
  resultsToCheck: boolean;
}

type SummaryInput = Pick<ProjectSummary, "peopleCount" | "counts" | "decisions">;
type JobInput = Pick<JobState, "activeJob" | "runState">;

export function deriveSteps(summary: SummaryInput, job: JobInput): StepsView {
  const { counts, decisions } = summary;
  const processing = job.activeJob === "process" || job.runState !== "idle";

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

  return {
    people,
    photos,
    results,
    current: currentStep({ people, photos, results }, job),
    resultsToCheck: resultsToCheck && job.activeJob !== "match",
  };
}

function currentStep(status: Record<StepId, StepStatus>, job: JobInput): StepId {
  if (job.activeJob === "enroll") return "people";
  if (job.activeJob === "scan" || job.activeJob === "process" || job.runState !== "idle") return "photos";
  if (job.activeJob === "match") return "results";
  return STEP_ORDER.find((id) => status[id] !== "done") ?? "results";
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
  }
}
