import { useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { api, type ProjectSummary } from "../../api";
import { AppHeader } from "../../components/app-header";
import { Reveal } from "../../components/motion";
import { ScreenLoading } from "../../components/screen-loading";
import { Callout } from "../../components/ui/callout";
import { toUserError, type UserError } from "../../lib/errors";
import { scrollBehavior } from "../../lib/use-focus";
import { useJobStore } from "../../state/job-store";
import {
  refreshSummary,
  setOpenProject,
  useLastExport,
} from "../../state/queries";
import { useShareStore } from "../../state/share-store";
import { hasProblems } from "../people/feedback";
import { RecoveryNotice } from "./RecoveryNotice";
import { StepCard } from "./StepCard";
import {
  deriveSteps,
  isStepLocked,
  type StepId,
  STEP_ORDER,
  type StepStatus,
  stepIsWorking,
} from "./steps";

// Each step's panel loads when its card is first opened.
const PeopleStep = lazy(() =>
  import("../people/PeopleStep").then((m) => ({ default: m.PeopleStep })),
);
const PhotosStep = lazy(() =>
  import("../photos/PhotosStep").then((m) => ({ default: m.PhotosStep })),
);
const ResultsStep = lazy(() =>
  import("../results/ResultsStep").then((m) => ({ default: m.ResultsStep })),
);
const ShareStep = lazy(() =>
  import("../share/ShareStep").then((m) => ({ default: m.ShareStep })),
);

interface ProjectHomeProps {
  summary: ProjectSummary;
  onOpenSettings: () => void;
  /** Opens the full-screen review of doubtful faces. */
  onOpenReview: () => void;
  /** Opens the people gallery. */
  onOpenPeople: () => void;
}

export function ProjectHome({
  summary,
  onOpenSettings,
  onOpenReview,
  onOpenPeople,
}: ProjectHomeProps) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const activeJob = useJobStore((s) => s.activeJob);
  const runState = useJobStore((s) => s.runState);
  const exportState = useJobStore((s) => s.exportState);
  const last = useLastExport();
  const shareRequested = useShareStore((s) => s.requested);
  const [closeError, setCloseError] = useState<UserError | null>(null);
  // The card the person opened by hand; otherwise the one that needs attention now.
  const [chosen, setChosen] = useState<StepId | "none" | null>(null);

  const steps = deriveSteps(
    summary,
    { activeJob, runState, exportState },
    {
      hasExport: last.data != null,
      unfinished: last.data?.unfinished === true,
    },
  );
  const hasExport = last.data != null;
  const locked = (id: StepId) => isStepLocked(id, summary, hasExport);
  const requested: StepId | null =
    chosen === "none" ? null : (chosen ?? steps.current);
  const expanded: StepId | null =
    requested && !locked(requested) ? requested : null;

  // Step headings, so a hand-off can scroll to the next card and put focus on it.
  const headings = useRef<Partial<Record<StepId, HTMLHeadingElement | null>>>(
    {},
  );
  const [arrival, setArrival] = useState<StepId | null>(null);

  // When the flow moves on (a step finishes), follow it instead of staying on an old card.
  // Exception: after adding people stay put, so more people can be added, the advice on photos to
  // fix is not hidden, and "Next" is the person's own choice.
  const previous = useRef(steps.current);
  // What is open right now, so a step change does not pull the person away from sharing.
  const shown = useRef<StepId | null>(null);
  shown.current = expanded;
  useEffect(() => {
    const before = previous.current;
    previous.current = steps.current;
    const stayOnPeople =
      before === "people" &&
      (hasProblems(useJobStore.getState().enrollResult) ||
        summary.peopleCount > 0);
    // Sharing is the last step: once the person is there, stay there while it runs and when it ends.
    const stayOnShare = shown.current === "share";
    setChosen(stayOnPeople ? "people" : stayOnShare ? "share" : null);
    if (before !== steps.current && !stayOnPeople && !stayOnShare) setArrival(steps.current);
  }, [steps.current]);

  // Runs after the new card is open: bring it into view and give it keyboard/screen-reader focus.
  useEffect(() => {
    if (!arrival) return;
    const heading = headings.current[arrival];
    heading?.scrollIntoView({ behavior: scrollBehavior(), block: "start" });
    heading?.focus({ preventScroll: true });
    setArrival(null);
  }, [arrival]);

  /** The "Next" buttons: close this card, open that one, and move focus there. */
  function goTo(id: StepId) {
    if (isStepLocked(id, summary, hasExport)) return;
    setChosen(id);
    setArrival(id);
  }

  // "Export only Ana" from the people gallery: open the share step with that choice ready.
  useEffect(() => {
    if (!shareRequested) return;
    useShareStore.getState().consumeRequest();
    goTo("share");
  }, [shareRequested]);

  /** The person read the "your project was repaired" notice. */
  async function dismissRecovery() {
    try {
      await api.dismissRecoveryNotice();
    } finally {
      await refreshSummary(client);
    }
  }

  async function closeProject() {
    setCloseError(null);
    try {
      await api.closeProject();
      useJobStore.getState().dispatch({ type: "reset" });
      useShareStore.getState().reset();
      setOpenProject(client, null);
    } catch (error) {
      setCloseError(toUserError(error));
    }
  }

  const summaries: Record<StepId, string> = {
    people:
      summary.peopleCount > 0
        ? t("steps.people.summary", { count: summary.peopleCount })
        : t("steps.people.summaryNone"),
    photos:
      summary.counts.total > 0
        ? t("steps.photos.summary", {
            count:
              summary.counts.total -
              summary.counts.pending -
              summary.counts.processing,
          })
        : t("steps.photos.summaryNone"),
    results:
      steps.results === "done" || steps.resultsToCheck
        ? t("steps.results.summary", {
            auto: summary.decisions.auto,
            review: summary.decisions.review,
          })
        : t("steps.results.summaryNone"),
    share: steps.shareUnfinished
      ? t("steps.share.summaryUnfinished")
      : steps.share === "done"
        ? t("steps.share.summaryDone")
        : t("steps.share.summaryNone"),
  };

  const status: Record<StepId, StepStatus> = steps;
  const titles: Record<StepId, string> = {
    people: t("steps.people.title"),
    photos: t("steps.photos.title"),
    results: t("steps.results.title"),
    share: t("steps.share.title"),
  };

  return (
    <>
      <AppHeader
        projectName={summary.name}
        onCloseProject={() => void closeProject()}
        onOpenSettings={onOpenSettings}
        onOpenFolder={() => void api.openProjectFolder().catch(() => undefined)}
      />
      <main className="mx-auto max-w-3xl space-y-4 px-4 py-8">
        <Reveal show={Boolean(closeError)}>
          {closeError && (
            <Callout tone="warn">
              {closeError.code === "busy"
                ? t("topBar.closeBusy")
                : closeError.message || t("errors.generic")}
            </Callout>
          )}
        </Reveal>

        <Reveal show={Boolean(summary.recovery)}>
          {summary.recovery && (
            <RecoveryNotice
              restoredAt={summary.recovery.restoredAt ?? null}
              onDismiss={() => void dismissRecovery()}
            />
          )}
        </Reveal>

        {STEP_ORDER.map((id, index) => (
          <div
            key={id}
            className="animate-enter"
            style={{ animationDelay: `${index * 90}ms` }}
          >
            <StepCard
              id={`step-${id}`}
              number={index + 1}
              title={titles[id]}
              summary={summaries[id]}
              status={status[id]}
              statusLabel={
                id === "results" && steps.resultsToCheck
                  ? t("steps.status.toCheck")
                  : id === "share" && steps.shareUnfinished
                    ? t("steps.status.toContinue")
                    : undefined
              }
              working={stepIsWorking(id, { activeJob, runState, exportState })}
              headingRef={(node) => {
                headings.current[id] = node;
              }}
              expanded={expanded === id}
              locked={locked(id)}
              lockedHint={id === "people" ? undefined : t(`steps.locked.${id}`)}
              onToggle={() => setChosen(expanded === id ? "none" : id)}
            >
              <Suspense fallback={<ScreenLoading compact />}>
                {/* Fades in when the panel's code arrives, instead of popping in after the spinner. */}
                <div className="animate-rise">
                  {id === "people" && (
                    <PeopleStep
                      peopleCount={summary.peopleCount}
                      onNext={() => goTo("photos")}
                    />
                  )}
                  {id === "photos" && (
                    <PhotosStep
                      summary={summary}
                      onGoToPeople={() => goTo("people")}
                      onNext={() => goTo("results")}
                    />
                  )}
                  {id === "results" && (
                    <ResultsStep
                      summary={summary}
                      photosReady={steps.photos === "done"}
                      onReview={onOpenReview}
                      onOpenPeople={onOpenPeople}
                      onNext={() => goTo("share")}
                    />
                  )}
                  {id === "share" && (
                    <ShareStep summary={summary} onReview={onOpenReview} />
                  )}
                </div>
              </Suspense>
            </StepCard>
          </div>
        ))}
      </main>
    </>
  );
}
