import type { TFunction } from "i18next";
import { AlertTriangle, Check, FolderOpen, UserCheck } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { EnrolledPerson, EnrollProgress, PhotoResult } from "../../api";
import { ErrorBanner } from "../../components/error-banner";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { Progress } from "../../components/ui/progress";
import type { UserError } from "../../lib/errors";
import { percentOf } from "../../lib/format";
import { cn } from "../../lib/utils";
import { displayName, hintKey, isProblem } from "./feedback";
import { FolderExample } from "./FolderExample";

export interface PeopleStepViewProps {
  peopleCount: number;
  /** Another job holds the single job slot. */
  busy: boolean;
  enrolling: boolean;
  progress: EnrollProgress | null;
  results: EnrolledPerson[] | null;
  error: UserError | null;
  onChoose: () => void;
  onDismissError: () => void;
}

export function PeopleStepView({
  peopleCount,
  busy,
  enrolling,
  progress,
  results,
  error,
  onChoose,
  onDismissError,
}: PeopleStepViewProps) {
  const { t } = useTranslation();
  const first = peopleCount === 0;

  return (
    <div className="space-y-6">
      <div className="space-y-2">
        <h3 className="text-lg font-bold">{t("people.heading")}</h3>
        <p>{t("people.explain")}</p>
      </div>

      <FolderExample />

      {error && (
        <ErrorBanner
          error={error}
          actionLabel={error.code === "busy" ? undefined : t("errors.chooseAnotherFolder")}
          onAction={onChoose}
          onDismiss={onDismissError}
        />
      )}

      {enrolling ? (
        <div className="space-y-2" aria-live="polite">
          <Progress
            label={t("people.progress", { done: progress?.done ?? 0, total: progress?.total ?? 0 })}
            value={progress ? percentOf(progress.done, progress.total) : null}
          />
          <p className="font-semibold">
            {progress ? t("people.working", { person: displayName(progress.person) }) : t("people.starting")}
          </p>
          {progress && <p className="text-muted">{t("people.progress", { done: progress.done, total: progress.total })}</p>}
        </div>
      ) : (
        <div className="space-y-3">
          <Button
            size="lg"
            variant={first ? "primary" : "secondary"}
            onClick={onChoose}
            disabled={busy}
            className="w-full sm:w-auto"
          >
            <FolderOpen aria-hidden />
            {first ? t("people.choose") : t("people.chooseAgain")}
          </Button>
          {busy && <p className="text-muted">{t("errors.busy")}</p>}
        </div>
      )}

      {peopleCount > 0 && !enrolling && (
        <p className="flex items-center gap-2 font-semibold text-success-ink">
          <UserCheck className="size-6" aria-hidden />
          {t("people.countReady", { count: peopleCount })}
        </p>
      )}

      {results && !enrolling && <EnrollResults people={results} />}
    </div>
  );
}

function EnrollResults({ people }: { people: EnrolledPerson[] }) {
  const { t } = useTranslation();
  if (people.length === 0) return <Callout tone="warn">{t("people.emptyResult")}</Callout>;
  const withProblems = people.some((p) => p.feedback.some(isProblem));

  return (
    <div className="space-y-3">
      <h3 className="text-lg font-bold">{t("people.resultsTitle")}</h3>
      <ul
        className="max-h-[28rem] divide-y divide-border overflow-y-auto rounded-md border border-border"
        // Keyboard users must be able to scroll this list.
        tabIndex={0}
        aria-label={t("people.resultsTitle")}
      >
        {people.map((person) => (
          <PersonRow key={person.name} person={person} />
        ))}
      </ul>
      {withProblems && <p className="text-muted">{t("people.fixHowTo")}</p>}
    </div>
  );
}

function PersonRow({ person }: { person: EnrolledPerson }) {
  const { t } = useTranslation();
  const problems = person.feedback.filter(isProblem);
  const kinds = [...new Set(problems.map((p) => p.result))];
  const ok = person.outcome !== "noUsablePhoto";
  return (
    <li className="space-y-2 px-4 py-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="min-w-0 flex-1 font-semibold">{displayName(person.name)}</span>
        <span
          className={cn(
            "inline-flex items-center gap-1.5 rounded-full px-3 py-0.5 font-semibold",
            ok ? "bg-success-soft text-success-ink" : "bg-warn-soft text-warn-ink",
          )}
        >
          {ok ? <Check className="size-4" strokeWidth={3} aria-hidden /> : <AlertTriangle className="size-4" aria-hidden />}
          {t(`people.outcome.${person.outcome}`)}
        </span>
        {person.accepted > 0 && <span className="text-muted">{t("people.photosUsed", { count: person.accepted })}</span>}
      </div>
      {problems.length > 0 && (
        <div className="space-y-1 text-muted">
          <ul className="space-y-0.5">
            {problems.map((p) => (
              <li key={p.file}>
                <span className="font-mono">{p.file}</span>: {describeProblem(t, p.result, p.faces)}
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
    </li>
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
