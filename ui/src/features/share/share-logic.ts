import type {
  CollageLayoutDto,
  ExportFailureDto,
  ExportFailureReason,
  ExportFinished,
  ExportOptionsDto,
  ExportPreviewDto,
  ExportProgress,
  LastExportDto,
} from "../../api";
import { percentOf } from "../../lib/format";

/** What is ticked on the share screen. */
export interface ShareChoices {
  folders: boolean;
  collages: boolean;
  zips: boolean;
  layout: CollageLayoutDto;
  /** Cut the zip files so each one fits in an email. */
  splitZips: boolean;
  eventName: string;
  /** Only this person; everybody when `null`. */
  person: { id: number; name: string } | null;
  /**
   * Also make the folder of faces nobody identified. Off unless ticked: they may be people who
   * gave no reference photo and no consent.
   */
  includeUnidentified: boolean;
}

/** A folder per person is what most people want; the rest is opt-in. */
export function defaultChoices(projectName: string): ShareChoices {
  return {
    folders: true,
    collages: false,
    zips: false,
    layout: "a4",
    splitZips: false,
    eventName: projectName,
    person: null,
    includeUnidentified: false,
  };
}

/** The choices of an earlier export, to start from what the person did last time. */
export function choicesFromOptions(options: ExportOptionsDto, projectName: string): ShareChoices {
  return {
    folders: options.folders,
    collages: options.collages,
    zips: options.zips,
    layout: options.collageLayout,
    splitZips: options.splitZips,
    eventName: options.eventName.trim() === "" ? projectName : options.eventName,
    person: null,
    includeUnidentified: options.includeUnidentified === true,
  };
}

/**
 * What is sent to the backend. Options that do not apply to what is ticked are switched off.
 * `language` is the one of the screen: it names the folders of the people nobody named.
 */
export function toOptions(choices: ShareChoices, language?: string): ExportOptionsDto {
  return {
    ...(language ? { language } : {}),
    folders: choices.folders,
    collages: choices.collages,
    zips: choices.zips,
    collageLayout: choices.layout,
    splitZips: choices.zips && choices.splitZips,
    personId: choices.person?.id ?? null,
    eventName: choices.collages ? choices.eventName.trim() : "",
    includeUnidentified: choices.includeUnidentified,
  };
}

export function hasSomethingToMake(choices: Pick<ShareChoices, "folders" | "collages" | "zips">): boolean {
  return choices.folders || choices.collages || choices.zips;
}

/** What the "how many people, how many photos" line says. */
export type PreviewText =
  /** Nobody has a confirmed photo yet (or the one person chosen has none). */
  | { kind: "none"; name: string | null }
  /** `people` are the ones on the list; the backend gives unnamed people ids below -1 and "unidentified" -1. */
  | { kind: "people"; people: number; photos: number; unnamed: number; unidentifiedPhotos: number }
  | { kind: "person"; name: string; photos: number };

export function describePreview(
  preview: Pick<ExportPreviewDto, "people" | "photoCount">,
  person: ShareChoices["person"],
): PreviewText {
  if (preview.photoCount === 0 || preview.people.length === 0) return { kind: "none", name: person?.name ?? null };
  if (person) return { kind: "person", name: person.name, photos: preview.photoCount };
  const named = preview.people.filter((p) => p.personId >= 0).length;
  const unnamed = preview.people.filter((p) => p.personId < -1).length;
  const unidentifiedPhotos = preview.people.find((p) => p.personId === -1)?.photoCount ?? 0;
  return { kind: "people", people: named, photos: preview.photoCount, unnamed, unidentifiedPhotos };
}

/** The last path segment, for a short label; the full path goes in a tooltip. */
export function folderName(path: string): string {
  const parts = path.split(/[\\/]/).filter((part) => part !== "");
  return parts.at(-1) ?? path;
}

/** A card offering to continue an export that did not finish. `null` when there is none. */
export interface UnfinishedCard {
  outDir: string;
  folder: string;
  /** Files still to make. */
  remaining: number;
  total: number;
  /** The destination is back (a USB drive may be unplugged): without it, continuing cannot work. */
  canContinue: boolean;
}

export function unfinishedCard(last: LastExportDto | null | undefined): UnfinishedCard | null {
  if (!last || !last.unfinished) return null;
  return {
    outDir: last.outDir,
    folder: folderName(last.outDir),
    remaining: last.counts.pending,
    total: last.counts.total,
    canContinue: last.folderExists,
  };
}

/** A card telling where the last (finished) export went, so its folder can be opened again. */
export interface LastDoneCard {
  outDir: string;
  folder: string;
  files: number;
  canOpen: boolean;
}

export function lastDoneCard(last: LastExportDto | null | undefined): LastDoneCard | null {
  if (!last || last.unfinished) return null;
  return {
    outDir: last.outDir,
    folder: folderName(last.outDir),
    files: last.counts.done,
    canOpen: last.folderExists,
  };
}

/** Whole percent of the files made, `null` before the first report. */
export function exportPercent(progress: Pick<ExportProgress, "done" | "total"> | null): number | null {
  return progress ? percentOf(progress.done, progress.total) : null;
}

export interface FailureSummary {
  /** The groups to list, as sent by the backend. */
  groups: ExportFailureDto[];
  /** Failed files that are not in `groups` (the backend lists only a screenful). */
  hidden: number;
  /** Each reason once, in the order it first appears: one piece of advice per reason. */
  reasons: ExportFailureReason[];
}

export function summarizeFailures(result: Pick<ExportFinished, "counts" | "failures">): FailureSummary {
  const listed = result.failures.reduce((sum, group) => sum + group.count, 0);
  return {
    groups: result.failures,
    hidden: Math.max(0, result.counts.failed - listed),
    reasons: [...new Set(result.failures.map((group) => group.reason))],
  };
}

/** How an export ended, for the "done" screen. */
export type Outcome = "complete" | "withProblems" | "stopped" | "nothing";

export function outcomeOf(result: Pick<ExportFinished, "counts" | "stopped">): Outcome {
  if (result.stopped) return "stopped";
  if (result.counts.total === 0) return "nothing";
  return result.counts.failed > 0 ? "withProblems" : "complete";
}
