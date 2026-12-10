import { useQueryClient } from "@tanstack/react-query";

import type { ProjectSummary } from "../../api";
import { useJobStore } from "../../state/job-store";
import { runMatch } from "./run-match";
import { ResultsStepView } from "./ResultsStepView";

interface ResultsStepProps {
  summary: ProjectSummary;
  photosReady: boolean;
  onReview: () => void;
  onOpenPeople: () => void;
  /** Opens step 4 (share). */
  onNext: () => void;
}

export function ResultsStep({ summary, photosReady, onReview, onOpenPeople, onNext }: ResultsStepProps) {
  const client = useQueryClient();
  const job = useJobStore();
  const { auto, review, unknown, manual } = summary.decisions;
  const decided = auto + review + unknown + manual;

  return (
    <ResultsStepView
      results={decided > 0 ? { auto: auto + manual, review, unknown } : null}
      photosReady={photosReady}
      peopleCount={summary.peopleCount}
      matching={job.activeJob === "match"}
      busy={job.activeJob !== null && job.activeJob !== "match"}
      busyJob={job.activeJob}
      error={job.error?.job === "match" ? job.error.error : null}
      onUpdate={() => void runMatch(client)}
      onDismissError={() => job.dispatch({ type: "dismiss-error" })}
      onReview={onReview}
      onOpenPeople={onOpenPeople}
      onNext={onNext}
    />
  );
}
