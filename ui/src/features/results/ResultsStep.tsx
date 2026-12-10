import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api, type ProjectSummary } from "../../api";
import type { UserError } from "../../lib/errors";
import { useJobStore } from "../../state/job-store";
import { queryKeys } from "../../state/queries";
import { nameUnnamed } from "./name-unnamed";
import { runMatch } from "./run-match";
import { ResultsStepView } from "./ResultsStepView";
import { UnnamedPeopleSection } from "./UnnamedPeopleSection";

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

  // The people nobody enrolled follow every change of the answers, since they are worked out
  // from the faces that are still unknown.
  const unnamed = useQuery({
    queryKey: queryKeys.unnamed(summary.decisions),
    queryFn: api.unnamedPeople,
    retry: false,
    enabled: decided > 0,
    staleTime: 0,
  });
  const [savingKey, setSavingKey] = useState<number | null>(null);
  const [nameError, setNameError] = useState<UserError | null>(null);

  async function giveName(key: number, name: string) {
    setNameError(null);
    setSavingKey(key);
    const outcome = await nameUnnamed(client, key, name);
    setSavingKey(null);
    if (!outcome.ok) setNameError(outcome.error);
  }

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
      unnamed={
        unnamed.data && (
          <UnnamedPeopleSection
            people={unnamed.data.people}
            unidentifiedPhotos={unnamed.data.unidentifiedPhotos}
            disabled={job.activeJob !== null}
            savingKey={savingKey}
            error={nameError}
            onName={(key, name) => void giveName(key, name)}
            onDismissError={() => setNameError(null)}
          />
        )
      }
    />
  );
}
