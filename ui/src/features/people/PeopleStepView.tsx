import type { TFunction } from "i18next";
import {
  AlertTriangle,
  ArrowRight,
  Check,
  FolderOpen,
  UserCheck,
} from "lucide-react";
import { type Ref, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import type {
  EnrolledPerson,
  EnrollProgress,
  JobKind,
  PhotoResult,
} from "../../api";
import { BusyNote } from "../../components/busy-note";
import { ErrorBanner } from "../../components/error-banner";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { AnimatedList, Reveal } from "../../components/motion";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "../../components/ui/collapsible";
import { Progress } from "../../components/ui/progress";
import type { UserError } from "../../lib/errors";
import { percentOf } from "../../lib/format";
import { useFocusOnMount } from "../../lib/use-focus";
import { cn } from "../../lib/utils";
import {
  displayName,
  hintKey,
  isProblem,
  summarizeEnrollment,
} from "./feedback";
import { HelpToggle } from "../../components/help-toggle";
import { AddPersonForm } from "./AddPersonForm";
import { FolderExample } from "./FolderExample";
import { PeopleList } from "./PeopleList";

export interface PeopleStepViewProps {
  peopleCount: number;
  /** Another job holds the single job slot. */
  busy: boolean;
  /** Which job it is, so the note can name it. */
  busyJob?: JobKind | null;
  enrolling: boolean;
  progress: EnrollProgress | null;
  results: EnrolledPerson[] | null;
  error: UserError | null;
  onChoose: () => void;
  /** Adds one person from a name and photos. Without it only the folder import is offered. */
  onAddPerson?: (name: string, images: string[]) => void;
  /** Opens the next step (photos). Offered once someone has been added. */
  onNext?: () => void;
  onDismissError: () => void;
}

export function PeopleStepView({
  peopleCount,
  busy,
  busyJob,
  enrolling,
  progress,
  results,
  error,
  onChoose,
  onAddPerson,
  onNext,
  onDismissError,
}: PeopleStepViewProps) {
  const { t } = useTranslation();
  const first = peopleCount === 0;

  // The button that was pressed is replaced by the progress block, and later by the results (or an
  // error): put focus where the new content is, so the person never ends up on nothing.
  const summaryRef = useRef<HTMLHeadingElement>(null);
  const chooseRef = useRef<HTMLButtonElement>(null);
  const wasEnrolling = useRef(enrolling);
  useEffect(() => {
    if (wasEnrolling.current && !enrolling)
      (results ? summaryRef : chooseRef).current?.focus();
    wasEnrolling.current = enrolling;
  }, [enrolling, results]);

  return (
    <div className="space-y-6">
      <div className="space-y-2">
        <h3 className="text-lg font-bold">{t("people.heading")}</h3>
        <p>{t("people.explain")}</p>
      </div>

      {!onAddPerson && (
        <HelpToggle label={t("people.howTo")}>
          <FolderExample />
        </HelpToggle>
      )}

      <Reveal show={Boolean(error)}>
        {error && (
          <ErrorBanner
            error={error}
            actionLabel={
              error.code === "busy"
                ? undefined
                : t("errors.chooseAnotherFolder")
            }
            onAction={onChoose}
            onDismiss={onDismissError}
          />
        )}
      </Reveal>

      {enrolling ? (
        <EnrollingBlock progress={progress} />
      ) : (
        <div className="animate-fade space-y-4">
          {onAddPerson && <AddPersonForm disabled={busy} onAdd={onAddPerson} />}
          {onAddPerson && (
            <div className="space-y-1">
              <p className="font-bold">{t("people.add.folderTitle")}</p>
              <p className="text-muted">{t("people.add.folderHelp")}</p>
            </div>
          )}
          <Button
            ref={chooseRef}
            size={first && !onAddPerson ? "lg" : "default"}
            variant={first && !onAddPerson ? "primary" : "secondary"}
            onClick={onChoose}
            disabled={busy}
            className={first && !onAddPerson ? "w-full sm:w-auto" : undefined}
          >
            <FolderOpen aria-hidden />
            {first ? t("people.choose") : t("people.chooseAgain")}
          </Button>
          {onAddPerson && (
            <HelpToggle label={t("people.howTo")}>
              <FolderExample />
            </HelpToggle>
          )}
          <Reveal show={busy}>
            <BusyNote job={busyJob} />
          </Reveal>
        </div>
      )}

      {onAddPerson && !enrolling && peopleCount > 0 && (
        <PeopleList version={peopleCount} />
      )}

      <Reveal show={peopleCount > 0 && !enrolling && !results}>
        <p className="flex items-center gap-2 font-semibold text-success-ink">
          <UserCheck className="size-6" aria-hidden />
          {t("people.countReady", { count: peopleCount })}
        </p>
      </Reveal>

      <Reveal show={Boolean(results) && !enrolling}>
        {results && <EnrollResults people={results} headingRef={summaryRef} />}
      </Reveal>

      <Reveal show={peopleCount > 0 && !enrolling && Boolean(onNext)}>
        <Button
          size="lg"
          variant="primary"
          onClick={onNext}
          className="w-full sm:w-auto"
        >
          {t("steps.next.photos")}
          <ArrowRight aria-hidden />
        </Button>
      </Reveal>
    </div>
  );
}

function EnrollingBlock({ progress }: { progress: EnrollProgress | null }) {
  const { t } = useTranslation();
  const heading = useFocusOnMount<HTMLHeadingElement>();
  return (
    <div className="animate-fade space-y-3" aria-live="polite">
      <h3 ref={heading} tabIndex={-1} className="text-lg font-bold">
        {t("people.enrollingTitle")}
      </h3>
      <Progress
        label={t("people.enrollingTitle")}
        valueText={t("people.progress", {
          done: progress?.done ?? 0,
          total: progress?.total ?? 0,
        })}
        value={progress ? percentOf(progress.done, progress.total) : null}
      />
      <p className="font-semibold">
        {progress
          ? t("people.working", { person: displayName(progress.person) })
          : t("people.starting")}
      </p>
      {progress && (
        <p className="text-muted">
          {t("people.progress", { done: progress.done, total: progress.total })}
        </p>
      )}
    </div>
  );
}

function EnrollResults({
  people,
  headingRef,
}: {
  people: EnrolledPerson[];
  headingRef: Ref<HTMLHeadingElement>;
}) {
  const { t } = useTranslation();
  if (people.length === 0)
    return <Callout tone="warn">{t("people.emptyResult")}</Callout>;

  const { ok, bad } = summarizeEnrollment(people);
  const problems = people.filter((p) => p.outcome === "noUsablePhoto");
  const ready = people.filter((p) => p.outcome !== "noUsablePhoto");

  return (
    <div className="space-y-4">
      <h3 ref={headingRef} tabIndex={-1} className="text-lg font-bold">
        {t("people.summaryAdded", { count: ok })}
        {bad > 0 && <> {t("people.summaryNeed", { count: bad })}</>}
      </h3>

      {problems.length > 0 && (
        <>
          <AnimatedList
            className="divide-y divide-border rounded-md border border-border"
            items={problems}
            keyOf={(person) => person.name}
            renderItem={(person) => <PersonRow person={person} />}
          />
          <p className="text-muted">{t("people.fixHowTo")}</p>
        </>
      )}

      {ready.length > 0 && (
        <Collapsible>
          <CollapsibleTrigger className="-ml-2">
            {t("people.showReady", { count: ready.length })}
          </CollapsibleTrigger>
          <CollapsibleContent>
            <AnimatedList
              className="mt-2 divide-y divide-border rounded-md border border-border"
              items={ready}
              keyOf={(person) => person.name}
              renderItem={(person) => <PersonRow person={person} />}
            />
          </CollapsibleContent>
        </Collapsible>
      )}
    </div>
  );
}

function PersonRow({ person }: { person: EnrolledPerson }) {
  const { t } = useTranslation();
  const problems = person.feedback.filter(isProblem);
  const kinds = [...new Set(problems.map((p) => p.result))];
  const ok = person.outcome !== "noUsablePhoto";
  return (
    <div className="space-y-2 px-4 py-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="min-w-0 flex-1 font-semibold">
          {displayName(person.name)}
        </span>
        <span
          className={cn(
            "inline-flex items-center gap-1.5 rounded-full px-3 py-0.5 font-semibold",
            ok
              ? "bg-success-soft text-success-ink"
              : "bg-warn-soft text-warn-ink",
          )}
        >
          {ok ? (
            <Check className="size-4" strokeWidth={3} aria-hidden />
          ) : (
            <AlertTriangle className="size-4" aria-hidden />
          )}
          {t(`people.outcome.${person.outcome}`)}
        </span>
        {person.accepted > 0 && (
          <span className="text-muted">
            {t("people.photosUsed", { count: person.accepted })}
          </span>
        )}
      </div>
      {problems.length > 0 && (
        <div className="space-y-1 text-muted">
          <ul className="space-y-0.5">
            {problems.map((p) => (
              <li key={p.file}>
                <span className="font-mono">{p.file}</span>:{" "}
                {describeProblem(t, p.result, p.faces)}
              </li>
            ))}
          </ul>
          {kinds.map((kind) => (
            <p key={kind} className="text-ink">
              {t(hintKey[kind])}
            </p>
          ))}
        </div>
      )}
    </div>
  );
}

function describeProblem(
  t: TFunction,
  result: Exclude<PhotoResult, "accepted">,
  faces?: number | null,
): string {
  if (result === "multipleFaces") {
    return faces && faces > 1
      ? t("people.feedback.multipleFaces", { count: faces })
      : t("people.feedback.multipleFacesNoCount");
  }
  return t(`people.feedback.${result}`);
}
