// Thin wrapper over the generated bindings: commands resolve with their data or reject
// with an `ApiError` (stable `code` + a plain-language `message`).
//
// The rest of the UI only ever imports `api` and `events` from here. In a plain browser
// during development, `installBackend` swaps in the fake backend (see ../mock).
import { type AppError, commands, events as realEvents } from "../bindings";

export type {
  AppError,
  Decisions,
  EngineFallback,
  EngineInfo,
  EngineOptions,
  EnginePreference,
  EngineReady,
  EnrolledPerson,
  EnrollFinished,
  EnrollProgress,
  JobError,
  JobKind,
  MatchSummary,
  PhotoCounts,
  PhotoFeedback,
  PhotoResult,
  ProcessFinished,
  ProcessProgress,
  ProcessState,
  ProjectSummary,
  RecentProject,
  RootInfo,
  RunStateDto,
  ScanFinished,
  ScanProgress,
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

const realApi = {
  createProject: (dir: string) => unwrap(commands.createProject(dir)),
  openProject: (dir: string) => unwrap(commands.openProject(dir)),
  closeProject: () => unwrap(commands.closeProject()),
  recentProjects: () => unwrap(commands.recentProjects()),
  projectSummary: () => unwrap(commands.projectSummary()),
  listRoots: () => unwrap(commands.listRoots()),
  addRoot: (path: string) => unwrap(commands.addRoot(path)),
  remapRoot: (id: number, path: string) => unwrap(commands.remapRoot(id, path)),
  scan: () => unwrap(commands.scan()),
  enrollFolder: (path: string) => unwrap(commands.enrollFolder(path)),
  startProcessing: (options: Parameters<typeof commands.startProcessing>[0] = null) =>
    unwrap(commands.startProcessing(options)),
  pauseProcessing: () => unwrap(commands.pauseProcessing()),
  resumeProcessing: () => unwrap(commands.resumeProcessing()),
  stopProcessing: () => unwrap(commands.stopProcessing()),
  runState: () => unwrap(commands.runState()),
  currentJob: () => unwrap(commands.currentJob()),
  engineStatus: () => unwrap(commands.engineStatus()),
  runMatch: () => unwrap(commands.runMatch()),
};

export type Api = typeof realApi;
/** The part of each generated event the UI uses. */
export type Events = { [K in keyof typeof realEvents]: Pick<(typeof realEvents)[K], "listen"> };

export interface Backend {
  api: Api;
  events: Events;
  /** Folder picker; `null` when the person cancels. */
  pickFolder: (title: string) => Promise<string | null>;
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

/** Opens the system folder picker. Resolves with the chosen path, or `null` on cancel. */
export async function pickFolder(title: string): Promise<string | null> {
  if (override) return override.pickFolder(title);
  const { open } = await import("@tauri-apps/plugin-dialog");
  const chosen = await open({ directory: true, multiple: false, title });
  return typeof chosen === "string" ? chosen : null;
}

/** True inside the Tauri window; false in a plain browser. */
export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}
