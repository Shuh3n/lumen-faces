import { ArrowLeft, Check, CheckCircle2, SkipForward, Undo2, Users } from "lucide-react";
import { type ReactNode, type RefObject, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { ReviewItemDto } from "../../api";
import { ErrorBanner } from "../../components/error-banner";
import { Kbd } from "../../components/kbd";
import { Reveal } from "../../components/motion";
import { Thumb } from "../../components/thumb";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { Progress } from "../../components/ui/progress";
import { Spinner } from "../../components/ui/spinner";
import type { UserError } from "../../lib/errors";
import { commandForKey, type ReviewCommand } from "./keymap";

export type ReviewStatus = "loading" | "asking" | "done";

export interface ReviewViewProps {
  status: ReviewStatus;
  /** The face being asked about. */
  item: ReviewItemDto | null;
  position: number;
  total: number;
  /** Faces answered so far in this review. */
  answered: number;
  /** The person said "that is not them" and is choosing who it is. */
  choosing: boolean;
  canUndo: boolean;
  /** The last thing that happened was an undo (read out to screen readers). */
  justUndone: boolean;
  /** Saving the last answer failed and the face came back. */
  saveFailed: boolean;
  error: UserError | null;
  onCommand: (command: ReviewCommand) => void;
  onRetry: () => void;
  onLeave: () => void;
  onSeePeople: () => void;
}

const firstName = (name: string) => name.trim().split(/\s+/)[0] ?? name;

/** The review screen: one face at a time, big buttons, the whole thing doable from the keyboard. */
export function ReviewView(props: ReviewViewProps) {
  const { t } = useTranslation();
  const { status, item, choosing, onCommand } = props;
  const alternatives = item ? Math.max(item.candidates.length - 1, 0) : 0;

  // Keyboard map. A held key must not answer a dozen faces, so repeats are ignored.
  useEffect(() => {
    if (status !== "asking" && status !== "done") return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.repeat) return;
      const command = commandForKey(event, { choosing, alternatives, hasFace: status === "asking" && item !== null });
      if (!command) return;
      event.preventDefault();
      onCommand(command);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [status, choosing, alternatives, item, onCommand]);

  return (
    <div className="flex min-h-screen flex-col">
      <header className="border-b border-border bg-surface">
        <div className="mx-auto flex min-h-16 max-w-5xl flex-wrap items-center gap-x-6 gap-y-2 px-4 py-2">
          <Button variant="ghost" onClick={props.onLeave}>
            <ArrowLeft aria-hidden />
            {t("review.leave")}
          </Button>
          <p className="flex-1 font-bold">{t("review.title")}</p>
          <Reveal show={status === "asking"}>
            <ProgressBar {...props} />
          </Reveal>
        </div>
      </header>

      <main className="mx-auto w-full max-w-5xl flex-1 space-y-6 px-4 py-6 sm:py-8">
        <Reveal show={props.saveFailed}>
          <Callout tone="error">{t("review.saveFailed")}</Callout>
        </Reveal>
        {status === "loading" && (props.error ? <LoadError {...props} /> : <Loading />)}
        {status === "asking" && item && <Asking {...props} item={item} alternatives={alternatives} />}
        {status === "done" && <AllDone {...props} />}
      </main>
    </div>
  );
}

// ------------------------------------------------------------------ pieces

function ProgressBar({ position, total, answered }: Pick<ReviewViewProps, "position" | "total" | "answered">) {
  const { t } = useTranslation();
  const label = t("review.position", { position, total });
  return (
    <div className="flex min-w-56 items-center gap-3">
      <Progress
        className="h-3 flex-1"
        value={total > 0 ? (answered / total) * 100 : 0}
        label={t("review.progressLabel")}
        valueText={label}
      />
      <span className="font-bold tabular-nums">{label}</span>
    </div>
  );
}

function Loading() {
  const { t } = useTranslation();
  return (
    <p className="flex animate-fade items-center gap-2 py-16 text-lg font-semibold" role="status">
      <Spinner className="size-6" />
      {t("review.loading")}
    </p>
  );
}

function LoadError({ error, onRetry }: Pick<ReviewViewProps, "error" | "onRetry">) {
  const { t } = useTranslation();
  if (!error) return null;
  return <ErrorBanner error={error} actionLabel={t("common.retry")} onAction={onRetry} />;
}

type AskingProps = ReviewViewProps & { item: ReviewItemDto; alternatives: number };

function Asking(props: AskingProps) {
  const { t } = useTranslation();
  const { item, choosing, position, total, justUndone, alternatives, onCommand } = props;
  const top = item.candidates[0];
  const primary = useRef<HTMLButtonElement>(null);
  const firstOption = useRef<HTMLButtonElement>(null);
  const nobody = useRef<HTMLButtonElement>(null);

  // The button that has focus changes with the step, so keyboard and screen-reader focus
  // follows it instead of falling back to the page.
  useEffect(() => {
    (choosing ? (firstOption.current ?? nobody.current) : primary.current)?.focus({ preventScroll: true });
  }, [choosing]);

  let announcement: string;
  if (choosing) announcement = t("review.announceChoosing");
  else if (justUndone) announcement = t("review.announceUndone", { position, total });
  else if (top) announcement = t("review.announce", { position, total, name: top.name });
  else announcement = t("review.announceNoSuggestion", { position, total });

  const heading = choosing ? t("review.chooseTitle") : top ? t("review.question", { name: top.name }) : t("review.questionNoSuggestion");

  return (
    <section aria-labelledby="review-question" className="animate-fade space-y-6">
      {/* The one thing screen readers hear when the face changes. */}
      <p className="sr-only" role="status" aria-live="polite" aria-atomic="true">
        {announcement}
      </p>

      <div className="space-y-2">
        <h1 id="review-question" className="text-2xl font-bold sm:text-3xl">
          {heading}
        </h1>
        {choosing ? (
          <p className="text-muted">{t("review.chooseHelp")}</p>
        ) : (
          (!top || item.lowQuality) && <p className="text-muted">{top ? t("review.lowQuality") : t("review.noSuggestion")}</p>
        )}
      </div>

      <div className="flex flex-wrap items-start gap-x-8 gap-y-6">
        <Figure caption={t("review.faceCaption")}>
          <Thumb
            kind="face"
            id={item.faceId}
            alt={t("review.faceAlt")}
            missingLabel={t("review.noPicture")}
            missingText={t("review.noPicture")}
            className="size-64 rounded-lg border-4 border-primary sm:size-80"
          />
        </Figure>

        <div className="flex flex-wrap items-start gap-6">
          {top && !choosing && (
            <Figure caption={t("review.referenceCaption", { name: firstName(top.name) })}>
              <Thumb
                kind="face"
                id={top.referenceFaceId ?? null}
                alt={t("review.referenceAlt", { name: top.name })}
                missingLabel={t("review.noPicture")}
                className="size-36 rounded-lg border-2 border-border-strong"
              />
            </Figure>
          )}
          <Figure caption={t("review.photoCaption")}>
            <Thumb
              kind="photo"
              id={item.photoId}
              alt={t("review.photoAlt")}
              missingLabel={t("review.photoOffline")}
              missingText={t("review.noPicture")}
              className="h-36 w-52 rounded-lg border-2 border-border"
            />
          </Figure>
        </div>
      </div>

      {choosing ? (
        <Choosing {...props} firstOption={firstOption} nobody={nobody} />
      ) : (
        <div className="space-y-3">
          {top ? (
            <Button
              ref={primary}
              variant="primary"
              size="lg"
              className="w-full sm:w-auto"
              aria-keyshortcuts="Y Enter"
              onClick={() => onCommand({ type: "yes" })}
            >
              <Check aria-hidden />
              {t("review.yes", { name: firstName(top.name) })}
              <Kbd decorative>Y</Kbd>
            </Button>
          ) : (
            <Button
              ref={primary}
              variant="primary"
              size="lg"
              className="w-full sm:w-auto"
              onClick={() => onCommand({ type: "nobody" })}
            >
              {t("review.nobody")}
              <Kbd decorative>N</Kbd>
            </Button>
          )}
          <div className="flex flex-wrap gap-3">
            {top && (
              <Button size="lg" aria-keyshortcuts="N" onClick={() => onCommand({ type: "not-them" })}>
                {t("review.notThem")}
                <Kbd decorative>N</Kbd>
              </Button>
            )}
            <Button size="lg" aria-keyshortcuts="S" onClick={() => onCommand({ type: "skip" })}>
              <SkipForward aria-hidden />
              {t("review.skip")}
              <Kbd decorative>S</Kbd>
            </Button>
            <UndoButton canUndo={props.canUndo} onCommand={onCommand} size="lg" />
          </div>
        </div>
      )}

      <KeyHints choosing={choosing} alternatives={alternatives} />
    </section>
  );
}

function Choosing({
  item,
  firstOption,
  nobody,
  canUndo,
  onCommand,
}: AskingProps & { firstOption: RefObject<HTMLButtonElement | null>; nobody: RefObject<HTMLButtonElement | null> }) {
  const { t } = useTranslation();
  const others = item.candidates.slice(1, 4);
  return (
    <div className="space-y-4">
      {others.length > 0 && (
        <ul className="grid gap-3 sm:max-w-md">
          {others.map((person, index) => (
            <li key={person.personId}>
              <Button
                ref={index === 0 ? firstOption : undefined}
                size="lg"
                variant="primary"
                className="w-full justify-start"
                onClick={() => onCommand({ type: "pick", index })}
              >
                <Kbd decorative>{index + 1}</Kbd>
                <Thumb
                  kind="face"
                  id={person.referenceFaceId ?? null}
                  alt=""
                  missingLabel={t("review.noPicture")}
                  className="size-10 shrink-0 rounded-full"
                />
                {t("review.chooseOption", { name: person.name })}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex flex-wrap gap-3">
        <Button ref={nobody} size="lg" onClick={() => onCommand({ type: "nobody" })}>
          {t("review.nobody")}
          <Kbd decorative>N</Kbd>
        </Button>
        <Button size="lg" variant="ghost" onClick={() => onCommand({ type: "back" })}>
          <ArrowLeft aria-hidden />
          {t("review.back")}
          <Kbd decorative>Esc</Kbd>
        </Button>
        <UndoButton canUndo={canUndo} onCommand={onCommand} size="lg" />
      </div>
    </div>
  );
}

function UndoButton({
  canUndo,
  onCommand,
  size,
}: {
  canUndo: boolean;
  onCommand: (command: ReviewCommand) => void;
  size?: "default" | "lg";
}) {
  const { t } = useTranslation();
  return (
    <Button size={size} disabled={!canUndo} aria-keyshortcuts="U Control+Z" onClick={() => onCommand({ type: "undo" })}>
      <Undo2 aria-hidden />
      {t("review.undo")}
      <Kbd decorative>U</Kbd>
    </Button>
  );
}

function Figure({ caption, children }: { caption: string; children: ReactNode }) {
  return (
    <figure className="m-0 space-y-2">
      {children}
      <figcaption className="max-w-64 text-muted">{caption}</figcaption>
    </figure>
  );
}

function KeyHints({ choosing, alternatives }: { choosing: boolean; alternatives: number }) {
  const { t } = useTranslation();
  const or = t("review.keys.or");
  return (
    <ul
      aria-label={t("review.keys.label")}
      className="flex flex-wrap items-center gap-x-5 gap-y-2 border-t border-border pt-4 text-muted"
    >
      <li className="font-semibold">{t("review.keys.label")}</li>
      {choosing ? (
        <>
          {alternatives > 0 && (
            <li className="flex items-center gap-1.5">
              <Kbd>1</Kbd>
              {alternatives > 1 && (
                <>
                  <span aria-hidden>–</span>
                  <Kbd>{Math.min(alternatives, 3)}</Kbd>
                </>
              )}
              {t("review.keys.pick")}
            </li>
          )}
          <li className="flex items-center gap-1.5">
            <Kbd>N</Kbd>
            {t("review.keys.nobody")}
          </li>
          <li className="flex items-center gap-1.5">
            <Kbd>Esc</Kbd>
            {t("review.keys.back")}
          </li>
        </>
      ) : (
        <>
          <li className="flex items-center gap-1.5">
            <Kbd>Y</Kbd> {or} <Kbd>Enter</Kbd> {t("review.keys.yes")}
          </li>
          <li className="flex items-center gap-1.5">
            <Kbd>N</Kbd>
            {t("review.keys.notThem")}
          </li>
          <li className="flex items-center gap-1.5">
            <Kbd>S</Kbd>
            {t("review.keys.skip")}
          </li>
        </>
      )}
      <li className="flex items-center gap-1.5">
        <Kbd>U</Kbd> {or} <Kbd>Ctrl+Z</Kbd> {t("review.keys.undo")}
      </li>
    </ul>
  );
}

function AllDone({ answered, canUndo, onCommand, onSeePeople, onLeave }: ReviewViewProps) {
  const { t } = useTranslation();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, []);
  return (
    <section aria-labelledby="review-done" className="mx-auto max-w-xl space-y-6 py-10 text-center">
      <CheckCircle2 aria-hidden className="mx-auto size-20 animate-pop text-success" />
      <div className="space-y-2" role="status">
        <h1 id="review-done" ref={heading} tabIndex={-1} className="text-3xl font-bold outline-offset-8">
          {t("review.doneTitle")}
        </h1>
        <p>{t("review.doneBody")}</p>
        {answered > 0 && <p className="text-muted">{t("review.doneCount", { count: answered })}</p>}
      </div>
      <div className="flex flex-wrap justify-center gap-3">
        <Button variant="primary" size="lg" onClick={onSeePeople}>
          <Users aria-hidden />
          {t("review.seePeople")}
        </Button>
        <Button size="lg" onClick={onLeave}>
          {t("review.leave")}
        </Button>
        {canUndo && <UndoButton canUndo onCommand={onCommand} size="lg" />}
      </div>
    </section>
  );
}
