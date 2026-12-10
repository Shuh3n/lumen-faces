import { FolderOpen, FolderSearch, Play, SearchCheck, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type {
  ExportFinished,
  ExportPreviewDto,
  ExportProgress,
  JobKind,
  LastExportDto,
  RunStateDto,
} from "../../api";
import { BusyNote } from "../../components/busy-note";
import { ErrorBanner } from "../../components/error-banner";
import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { Checkbox } from "../../components/ui/checkbox";
import { RadioGroup, RadioItem } from "../../components/ui/radio-group";
import { Spinner } from "../../components/ui/spinner";
import type { UserError } from "../../lib/errors";
import { cn } from "../../lib/utils";
import { ChoiceCard } from "./ChoiceCard";
import { ExportPanel } from "./ExportPanel";
import { CollageArt, FoldersArt, ZipArt } from "./illustrations";
import { ShareResult } from "./ShareResult";
import {
  describePreview,
  hasSomethingToMake,
  lastDoneCard,
  type ShareChoices,
  unfinishedCard,
} from "./share-logic";

export type PreviewState =
  | { status: "loading" }
  | { status: "error"; error: UserError }
  | { status: "ready"; data: ExportPreviewDto };

export interface ShareStepViewProps {
  choices: ShareChoices;
  onChoicesChange: (next: ShareChoices) => void;
  preview: PreviewState;
  /** The export started last, with what is left to do when it did not finish. */
  last: LastExportDto | null | undefined;
  exportState: RunStateDto;
  progress: ExportProgress | null;
  /** How this session's export ended, until the person starts another. */
  result: ExportFinished | null;
  /** Another job (people, photos, results) holds the single job slot. */
  busy: boolean;
  busyJob?: JobKind | null;
  error: UserError | null;
  /** Asks where to save, then starts. */
  onChoose: () => void;
  /** Finishes the unfinished export of the last folder. */
  onContinue: () => void;
  /** Makes again what failed, in the same folder. */
  onRetryFailed: () => void;
  onPause: () => void;
  onResume: () => void;
  onStop: () => void;
  onOpenFolder: (path: string) => void;
  /** Leaves the "done" screen. */
  onNewExport: () => void;
  /** Opens the review of the faces that are not sure yet. */
  onReview: () => void;
  onDismissError: () => void;
  onRetry: () => void;
}

export function ShareStepView(props: ShareStepViewProps) {
  const { exportState, result } = props;
  const running = exportState !== "idle";
  // After the export (or its result) the choices come back: focus lands on their heading, because
  // the button that was pressed is gone. The first time the step opens, focus is left alone.
  const cameBack = useRef(false);
  if (running || result) cameBack.current = true;

  if (running) {
    return (
      <div className="animate-fade space-y-6">
        <Reveal show={Boolean(props.error)}>
          {props.error && <ErrorBanner error={props.error} onDismiss={props.onDismissError} />}
        </Reveal>
        <ExportPanel
          state={exportState}
          progress={props.progress}
          onPause={props.onPause}
          onResume={props.onResume}
          onStop={props.onStop}
        />
      </div>
    );
  }
  if (result) {
    return (
      <div className="animate-fade space-y-6">
        <Reveal show={Boolean(props.error)}>
          {props.error && <ErrorBanner error={props.error} onDismiss={props.onDismissError} />}
        </Reveal>
        <ShareResult
          result={result}
          onOpenFolder={() => props.onOpenFolder(result.outDir)}
          onContinue={props.onContinue}
          onRetry={props.onRetryFailed}
          onNewExport={props.onNewExport}
        />
      </div>
    );
  }
  return <Choices {...props} focusHeading={cameBack.current} />;
}

// ------------------------------------------------------------------ choices

function Choices(props: ShareStepViewProps & { focusHeading: boolean }) {
  const { t } = useTranslation();
  const { choices, preview, last } = props;
  const heading = useRef<HTMLHeadingElement>(null);
  const firstCard = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (props.focusHeading) heading.current?.focus();
  }, [props.focusHeading]);

  // "Choose where to save" stays pressable even with nothing ticked: a greyed-out button explains
  // nothing. The missing piece is said out loud instead, and focus goes to the first choice.
  const [missing, setMissing] = useState(false);

  const unfinished = unfinishedCard(last);
  const finished = lastDoneCard(last);
  const nothingToShare = preview.status === "ready" && preview.data.photoCount === 0;
  const locked = props.busy;

  const set = (patch: Partial<ShareChoices>) => {
    setMissing(false);
    props.onChoicesChange({ ...choices, ...patch });
  };

  function choose() {
    if (!hasSomethingToMake(choices)) {
      setMissing(true);
      firstCard.current?.focus();
      return;
    }
    props.onChoose();
  }

  const showMissing = missing && !hasSomethingToMake(choices);

  return (
    <div className="animate-fade space-y-6">
      <div className="space-y-2">
        <h3 ref={heading} tabIndex={-1} className="text-lg font-bold outline-offset-4">
          {t("share.heading")}
        </h3>
        <p>{t("share.explain")}</p>
      </div>

      <Reveal show={Boolean(props.error)}>
        {props.error && (
          <ErrorBanner
            error={props.error}
            actionLabel={props.error.code === "busy" ? undefined : t("common.retry")}
            onAction={props.onRetry}
            onDismiss={props.onDismissError}
          />
        )}
      </Reveal>

      <Reveal show={Boolean(unfinished)}>
        {unfinished && (
        <Callout
          tone="info"
          title={t("share.unfinished.title")}
          actions={
            <Button variant="primary" onClick={props.onContinue} disabled={!unfinished.canContinue || locked}>
              <Play aria-hidden />
              {t("share.continue")}
            </Button>
          }
        >
          <p title={unfinished.outDir}>{t("share.unfinished.body", { count: unfinished.remaining, folder: unfinished.folder })}</p>
          {!unfinished.canContinue && <p className="font-semibold">{t("share.unfinished.folderGone")}</p>}
        </Callout>
        )}
      </Reveal>

      <Reveal show={Boolean(choices.person)}>
        {choices.person && (
          <div className="flex flex-wrap items-center gap-3 rounded-md bg-primary-soft p-3 text-on-primary-soft">
            <p className="min-w-0 flex-1 font-semibold">{t("share.onlyOne", { name: choices.person.name })}</p>
            <Button onClick={() => set({ person: null })}>
              <X aria-hidden />
              {t("share.everyone")}
            </Button>
          </div>
        )}
      </Reveal>

      <fieldset className="space-y-3" aria-describedby={showMissing ? "share-missing" : undefined}>
        <legend className="mb-2 text-lg font-bold">{t("share.legend")}</legend>

        <ChoiceCard
          id="share-folders"
          checkboxRef={firstCard}
          checked={choices.folders}
          onCheckedChange={(folders) => set({ folders })}
          title={t("share.folders.title")}
          hint={t("share.folders.hint")}
          art={<FoldersArt />}
        />

        <ChoiceCard
          id="share-collages"
          checked={choices.collages}
          onCheckedChange={(collages) => set({ collages })}
          title={t("share.collages.title")}
          hint={t("share.collages.hint")}
          art={<CollageArt />}
        >
          <fieldset className="space-y-1">
            <legend className="mb-1 font-bold">{t("share.layout.legend")}</legend>
            <RadioGroup
              value={choices.layout}
              onValueChange={(value) => set({ layout: value === "phone" ? "phone" : "a4" })}
              aria-label={t("share.layout.legend")}
            >
              <Option id="share-layout-a4" value="a4" label={t("share.layout.a4")} />
              <Option id="share-layout-phone" value="phone" label={t("share.layout.phone")} />
            </RadioGroup>
          </fieldset>
          <div className="space-y-1">
            <label htmlFor="share-event" className="block font-bold">
              {t("share.event.label")}
            </label>
            <input
              id="share-event"
              type="text"
              value={choices.eventName}
              maxLength={80}
              onChange={(event) => set({ eventName: event.target.value })}
              aria-describedby="share-event-hint"
              className="min-h-11 w-full rounded-md border-2 border-border-strong bg-surface px-3 text-base text-ink"
            />
            <p id="share-event-hint" className="text-on-primary-soft">
              {t("share.event.hint")}
            </p>
          </div>
        </ChoiceCard>

        <ChoiceCard
          id="share-zips"
          checked={choices.zips}
          onCheckedChange={(zips) => set({ zips })}
          title={t("share.zips.title")}
          hint={t("share.zips.hint")}
          art={<ZipArt />}
        >
          <label htmlFor="share-split" className="flex min-h-11 cursor-pointer items-start gap-3 rounded-md px-1">
            <Checkbox
              id="share-split"
              checked={choices.splitZips}
              onCheckedChange={(value) => set({ splitZips: value === true })}
              className="mt-0.5"
            />
            <span>
              <span className="block font-bold">{t("share.zips.split")}</span>
              <span className="block text-on-primary-soft">{t("share.zips.splitHint")}</span>
            </span>
          </label>
        </ChoiceCard>

        <div className="flex min-h-11 items-start gap-3 px-1">
          <Checkbox
            id="share-unidentified"
            checked={choices.includeUnidentified}
            onCheckedChange={(value) => set({ includeUnidentified: value === true })}
            aria-describedby="share-unidentified-hint"
            className="mt-0.5"
          />
          <div>
            <label htmlFor="share-unidentified" className="block cursor-pointer font-bold">
              {t("share.unidentified.label")}
            </label>
            <p id="share-unidentified-hint" className="text-muted">
              {t("share.unidentified.hint")}
            </p>
          </div>
        </div>

        <Reveal show={showMissing}>
          <p id="share-missing" role="alert" className="font-semibold text-danger-ink">
            {t("share.nothingChosen")}
          </p>
        </Reveal>
      </fieldset>

      <PreviewLine preview={preview} person={choices.person} onRetry={props.onRetry} />

      <Reveal show={preview.status === "ready" && preview.data.toCheck > 0}>
        {preview.status === "ready" && (
        <Callout
          tone="info"
          title={t("share.toCheck.title", { count: preview.data.toCheck })}
          actions={
            <Button onClick={props.onReview}>
              <SearchCheck aria-hidden />
              {t("share.toCheck.action")}
            </Button>
          }
        >
          {t("share.toCheck.body")}
        </Callout>
        )}
      </Reveal>

      <div className="space-y-2">
        <Button
          size="lg"
          variant="primary"
          onClick={choose}
          disabled={locked || nothingToShare}
          className="w-full sm:w-auto"
          aria-describedby="share-start-hint"
        >
          <FolderSearch aria-hidden />
          {t("share.start")}
        </Button>
        <p id="share-start-hint" className="text-muted">
          {nothingToShare ? t("share.startNothing") : t("share.startHint")}
        </p>
        <Reveal show={locked}>
          <BusyNote job={props.busyJob} />
        </Reveal>
      </div>

      <Reveal show={Boolean(finished)}>
        {finished && (
        <div className="flex flex-wrap items-center gap-3 rounded-md border border-border bg-sunken p-4">
          <p className="min-w-0 flex-1" title={finished.outDir}>
            <span className="block font-bold">{t("share.last.title")}</span>
            {t("share.last.body", { count: finished.files, folder: finished.folder })}
          </p>
          <Button onClick={() => props.onOpenFolder(finished.outDir)} disabled={!finished.canOpen}>
            <FolderOpen aria-hidden />
            {t("share.openFolder")}
          </Button>
        </div>
        )}
      </Reveal>
    </div>
  );
}

/** "Se van a preparar las fotos de 48 personas (1.230 fotos)". Polite, so a change is heard once. */
function PreviewLine({
  preview,
  person,
  onRetry,
}: {
  preview: PreviewState;
  person: ShareChoices["person"];
  onRetry: () => void;
}) {
  const { t } = useTranslation();
  if (preview.status === "error") {
    return <ErrorBanner error={preview.error} actionLabel={t("common.retry")} onAction={onRetry} />;
  }
  if (preview.status === "loading") {
    return (
      <p className="flex items-center gap-2 font-semibold" role="status">
        <Spinner className="size-5" />
        {t("share.preview.loading")}
      </p>
    );
  }
  const text = describePreview(preview.data, person);
  const photos = (count: number) => t("share.preview.photos", { count });
  return (
    <div role="status" className="space-y-1">
      <p className={cn("text-lg font-semibold", text.kind === "none" && "text-muted")}>
        {text.kind === "none"
          ? text.name
            ? t("share.preview.noneOne", { name: text.name })
            : t("share.preview.none")
          : text.kind === "person"
            ? t("share.preview.person", { name: text.name, photos: photos(text.photos) })
            : text.people > 0
              ? t("share.preview.people", { count: text.people, photos: photos(text.photos) })
              : t("share.preview.onlyOthers", { photos: photos(text.photos) })}
      </p>
      <Reveal show={text.kind === "people" && text.unnamed > 0}>
        <p className="text-muted">{t("share.preview.unnamed", { count: text.kind === "people" ? text.unnamed : 0 })}</p>
      </Reveal>
      <Reveal show={text.kind === "people" && text.unidentifiedPhotos > 0}>
        <p className="text-muted">
          {t("share.preview.unidentified", { photos: photos(text.kind === "people" ? text.unidentifiedPhotos : 0) })}
        </p>
      </Reveal>
    </div>
  );
}

/** The whole row is the click target (>= 44 px), not just the dot. */
function Option({ id, value, label }: { id: string; value: string; label: string }) {
  return (
    <label htmlFor={id} className="flex min-h-11 cursor-pointer items-center gap-3 rounded-md px-1 transition-interactive hover:bg-primary-soft">
      <RadioItem id={id} value={value} />
      <span>{label}</span>
    </label>
  );
}
