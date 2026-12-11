// Thin wrapper over the generated bindings: commands resolve with their data or reject
// with an `ApiError` (stable `code` + a plain-language `message`).
//
// The rest of the UI only ever imports `api` and `events` from here. In a plain browser
// during development, `installBackend` swaps in the fake backend (see ../mock).
import { convertFileSrc } from "@tauri-apps/api/core";

import {
  type AppError,
  commands,
  type ExportOptionsDto,
  events as realEvents,
  type FaceDecision,
} from "../bindings";

export type {
  AppError,
  BackupWarning,
  CalibrationDto,
  CandidateDto,
  CollageLayoutDto,
  Decisions,
  DeletedPersonDto,
  EngineFallback,
  EngineInfo,
  EngineOptions,
  EnginePreference,
  EngineReady,
  EnrolledPerson,
  EnrollFinished,
  EnrollProgress,
  ExportCountsDto,
  ExportFailureDto,
  ExportFailureReason,
  ExportFinished,
  ExportKindDto,
  ExportOptionsDto,
  ExportPersonDto,
  ExportPreviewDto,
  ExportProgress,
  ExportState,
  FaceDecision,
  GalleryItemDto,
  GalleryPageDto,
  JobError,
  JobKind,
  LastExportDto,
  MatchSummary,
  NamedPersonDto,
  PhotoCounts,
  PhotoFeedback,
  PersonDto,
  PhotoResult,
  ProcessFinished,
  ProcessProgress,
  ProcessState,
  ProjectSummary,
  PurgeSummaryDto,
  RecentProject,
  RecoveryNotice,
  ReviewItemDto,
  ReviewPageDto,
  RootInfo,
  RootUnavailable,
  RunStateDto,
  ScanFinished,
  ScanProgress,
  Strictness,
  UndoResultDto,
  UnnamedPeopleDto,
  UnnamedPersonDto,
  UpdateConsent,
  UpdateNotice,
  WaitingRoot,
} from "../bindings";

export class ApiError extends Error {
  readonly code: string;

  constructor(error: AppError) {
    super(error.message);
    this.name = "ApiError";
    this.code = error.code;
  }
}

type Outcome<T> = { status: "ok"; data: T } | { status: "error"; error: AppError };

export async function unwrap<T>(call: Promise<Outcome<T>>): Promise<T> {
  const outcome = await call;
  if (outcome.status === "ok") return outcome.data;
  throw new ApiError(outcome.error);
}

/**
 * Part of every thumbnail address. Face and photo numbers repeat from one project to the next
 * and the window may keep images between runs, so each opened project gets its own value.
 */
let thumbEpoch = Date.now().toString(36);

const realApi = {
  createProject: async (dir: string) => {
    const summary = await unwrap(commands.createProject(dir));
    thumbEpoch = Date.now().toString(36);
    return summary;
  },
  openProject: async (dir: string) => {
    const summary = await unwrap(commands.openProject(dir));
    thumbEpoch = Date.now().toString(36);
    return summary;
  },
  closeProject: () => unwrap(commands.closeProject()),
  recentProjects: () => unwrap(commands.recentProjects()),
  projectSummary: () => unwrap(commands.projectSummary()),
  listRoots: () => unwrap(commands.listRoots()),
  addRoot: (path: string) => unwrap(commands.addRoot(path)),
  remapRoot: (id: number, path: string) => unwrap(commands.remapRoot(id, path)),
  removeRoot: (id: number) => unwrap(commands.removeRoot(id)),
  scan: () => unwrap(commands.scan()),
  enrollFolder: (path: string) => unwrap(commands.enrollFolder(path)),
  addPerson: (name: string, images: string[]) => unwrap(commands.addPerson(name, images)),
  peoplePhotos: () => unwrap(commands.peoplePhotos()),
  /** Adds photos to a person and/or removes some of theirs (one always stays). */
  updatePersonPhotos: (name: string, add: string[], remove: string[]) =>
    unwrap(commands.updatePersonPhotos(name, add, remove)),
  /** A small picture of a JPG or PNG file, as an address an <img> can show. */
  previewImage: (path: string, longSide: number) => unwrap(commands.previewImage(path, longSide)),
  /** Shows the project folder in the file manager. */
  openProjectFolder: () => unwrap(commands.openProjectFolder()),
  startProcessing: (options: Parameters<typeof commands.startProcessing>[0] = null) =>
    unwrap(commands.startProcessing(options)),
  pauseProcessing: () => unwrap(commands.pauseProcessing()),
  resumeProcessing: () => unwrap(commands.resumeProcessing()),
  stopProcessing: () => unwrap(commands.stopProcessing()),
  runState: () => unwrap(commands.runState()),
  currentJob: () => unwrap(commands.currentJob()),
  engineStatus: () => unwrap(commands.engineStatus()),
  runMatch: () => unwrap(commands.runMatch()),
  reviewQueue: (includeUnknown: boolean, offset: number, limit: number) =>
    unwrap(commands.reviewQueue(includeUnknown, offset, limit)),
  /** Resolves with how many answers can now be undone. */
  decideFace: (faceId: number, decision: FaceDecision) => unwrap(commands.decideFace(faceId, decision)),
  undoDecisions: (n: number) => unwrap(commands.undoDecisions(n)),
  peopleList: () => unwrap(commands.peopleList()),
  /** People nobody enrolled whom Lumen noticed in several photos, and the photos left unidentified. */
  unnamedPeople: () => unwrap(commands.unnamedPeople()),
  /** Turns an unnamed person into a real one (by the `key` of the list) and sorts the faces again. */
  nameUnnamedPerson: (key: number, name: string) => unwrap(commands.nameUnnamedPerson(key, name)),
  personGallery: (personId: number, offset: number, limit: number) =>
    unwrap(commands.personGallery(personId, offset, limit)),
  calibrationSuggestion: () => unwrap(commands.calibrationSuggestion()),
  applyCalibration: () => unwrap(commands.applyCalibration()),
  resetCalibration: () => unwrap(commands.resetCalibration()),
  exportPreview: (options: ExportOptionsDto) => unwrap(commands.exportPreview(options)),
  startExport: (outDir: string, options: ExportOptionsDto) => unwrap(commands.startExport(outDir, options)),
  pauseExport: () => unwrap(commands.pauseExport()),
  resumeExport: () => unwrap(commands.resumeExport()),
  stopExport: () => unwrap(commands.stopExport()),
  exportState: () => unwrap(commands.exportState()),
  /** What the project remembers of its last export; `null` when there was none. */
  lastExport: () => unwrap(commands.lastExport()),
  /** Shows a folder of the last export in File Explorer. Refuses any other folder. */
  openFolder: (path: string) => unwrap(commands.openFolder(path)),
  /** Forgets every face found in the photos and every reference photo. Cannot be undone. */
  purgeBiometrics: () => unwrap(commands.purgeBiometrics()),
  /** Removes one person and sorts the faces again. Cannot be undone. */
  deletePerson: (personId: number) => unwrap(commands.deletePerson(personId)),
  /** Writes the support report (a .zip without photos, names or faces) to a chosen file. */
  saveDiagnostics: (path: string) => unwrap(commands.saveDiagnostics(path)),
  /** The "your project was repaired" notice was read. */
  dismissRecoveryNotice: () => unwrap(commands.dismissRecoveryNotice()),
  /** What the person answered about checking for new versions (`unanswered` until they decide). */
  updateConsent: () => unwrap(commands.updateConsent()),
  /** Saves the answer: `true` checks for a new version when the app starts, `false` never does. */
  setUpdateConsent: (enabled: boolean) => unwrap(commands.setUpdateConsent(enabled)),
  /** The newer version, when there is one and the person agreed. Never fails: `null` otherwise. */
  checkForUpdate: () => unwrap(commands.checkForUpdate()),
  /** Opens the download page in the browser. The address is fixed in Rust. */
  openDownloadPage: () => unwrap(commands.openDownloadPage()),
};

export type Api = typeof realApi;
/** The part of each generated event the UI uses. */
export type Events = { [K in keyof typeof realEvents]: Pick<(typeof realEvents)[K], "listen"> };

export type ThumbKind = "face" | "photo";

export interface Backend {
  api: Api;
  events: Events;
  /** Where a thumbnail lives; the real backend serves them through the `lumen-thumb` protocol. */
  thumbUrl: (kind: ThumbKind, id: number) => string;
  /** Folder picker; `null` when the person cancels. */
  pickFolder: (title: string) => Promise<string | null>;
  /** "Save as" dialog; `null` when the person cancels. */
  pickSaveFile: (title: string, defaultName: string) => Promise<string | null>;
  /** Photo picker (JPG and PNG, several at once); empty when the person cancels. */
  pickImages: (title: string) => Promise<string[]>;
  /** Calls back while files are dragged over the window and when they are dropped. */
  listenFileDrops: (handlers: FileDropHandlers) => Promise<() => void>;
}

export interface FileDropHandlers {
  /** `true` while something is dragged over the window, `false` when it leaves or is dropped. */
  onHover: (over: boolean) => void;
  onDrop: (paths: string[]) => void;
}

let override: Backend | null = null;

/** Replaces the real backend. Only the dev-time browser mock calls this. */
export function installBackend(backend: Backend | null): void {
  override = backend;
}

function delegate<T extends object>(current: () => T): T {
  return new Proxy({} as T, { get: (_target, key) => Reflect.get(current(), key) });
}

export const api: Api = delegate(() => override?.api ?? realApi);
export const events: Events = delegate(() => override?.events ?? realEvents);

/**
 * Address of a face or photo thumbnail, for an `<img>`. A thumbnail that cannot be made (photo
 * on an unplugged drive) answers 404, so the image fails to load: show a placeholder then.
 */
export function thumbUrl(kind: ThumbKind, id: number): string {
  if (override) return override.thumbUrl(kind, id);
  return `${convertFileSrc(`${kind}/${id}`, "lumen-thumb")}?e=${thumbEpoch}`;
}

/** Opens the system folder picker. Resolves with the chosen path, or `null` on cancel. */
export async function pickFolder(title: string): Promise<string | null> {
  if (override) return override.pickFolder(title);
  const { open } = await import("@tauri-apps/plugin-dialog");
  const chosen = await open({ directory: true, multiple: false, title });
  return typeof chosen === "string" ? chosen : null;
}

/** Opens the system photo picker. Resolves with the chosen paths, or `[]` on cancel. */
export async function pickImages(title: string): Promise<string[]> {
  if (override) return override.pickImages(title);
  const { open } = await import("@tauri-apps/plugin-dialog");
  const chosen = await open({
    multiple: true,
    directory: false,
    title,
    filters: [{ name: "JPG, PNG", extensions: ["jpg", "jpeg", "png"] }],
  });
  if (Array.isArray(chosen)) return chosen;
  return typeof chosen === "string" ? [chosen] : [];
}

/** Listens for files dropped on the window. Returns the function that stops listening. */
export async function listenFileDrops(handlers: FileDropHandlers): Promise<() => void> {
  if (override) return override.listenFileDrops(handlers);
  if (!isTauri()) return () => {};
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");
  return getCurrentWebview().onDragDropEvent((event) => {
    const { type } = event.payload;
    if (type === "enter" || type === "over") handlers.onHover(true);
    else if (type === "leave") handlers.onHover(false);
    else if (type === "drop") {
      handlers.onHover(false);
      handlers.onDrop(event.payload.paths);
    }
  });
}

/** Opens the system "save as" dialog for a .zip. Resolves with the chosen path, or `null` on cancel. */
export async function pickSaveFile(title: string, defaultName: string): Promise<string | null> {
  if (override) return override.pickSaveFile(title, defaultName);
  const { save } = await import("@tauri-apps/plugin-dialog");
  const chosen = await save({ title, defaultPath: defaultName, filters: [{ name: "ZIP", extensions: ["zip"] }] });
  return typeof chosen === "string" ? chosen : null;
}

/** True inside the Tauri window; false in a plain browser. */
export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}
