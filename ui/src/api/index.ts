// Thin wrapper over the generated bindings: commands resolve with their data or reject
// with an `ApiError` (stable `code` + a plain-language `message`).
import { type AppError, commands, events } from "../bindings";

export type {
  AppError,
  EngineOptions,
  JobKind,
  MatchSummary,
  PhotoCounts,
  ProjectSummary,
  RecentProject,
  RootInfo,
  RunStateDto,
} from "../bindings";
export { events };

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

export const api = {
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
  runMatch: () => unwrap(commands.runMatch()),
};
