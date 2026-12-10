import { create } from "zustand";

import type {
  BackupWarning,
  EngineFallback,
  EngineInfo,
  EngineReady,
  EnrolledPerson,
  EnrollFinished,
  EnrollProgress,
  ExportFinished,
  ExportProgress,
  ExportState,
  JobError,
  JobKind,
  ProcessFinished,
  ProcessProgress,
  ProcessState,
  RootUnavailable,
  RunStateDto,
  ScanFinished,
  ScanProgress,
} from "../api";

/** What the UI knows about the background job right now. Fed by backend events. */
export interface JobState {
  activeJob: JobKind | null;
  runState: RunStateDto;
  scan: ScanProgress | null;
  scanResult: ScanFinished | null;
  enroll: EnrollProgress | null;
  enrollResult: EnrolledPerson[] | null;
  process: ProcessProgress | null;
  processResult: ProcessFinished | null;
  /** State of the export run; separate from `runState`, which is the search for people. */
  exportState: RunStateDto;
  exportProgress: ExportProgress | null;
  /** How the export of this session ended; kept until the person starts another one. */
  exportResult: ExportFinished | null;
  /** Which engine is in use, once the models are loaded. */
  engine: "gpu" | "cpu" | null;
  /** True when the graphics card was given up on. A calm notice, not an error. */
  fellBack: boolean;
  /** Photo folders that could not be reached during this run (an unplugged drive). */
  unreachable: RootUnavailable[];
  /** The safety copy could not be made during this run. A calm notice; the work goes on. */
  backupWarning: BackupWarning | null;
  error: JobError | null;
}

export const initialJobState: JobState = {
  activeJob: null,
  runState: "idle",
  scan: null,
  scanResult: null,
  enroll: null,
  enrollResult: null,
  process: null,
  processResult: null,
  exportState: "idle",
  exportProgress: null,
  exportResult: null,
  engine: null,
  fellBack: false,
  unreachable: [],
  backupWarning: null,
  error: null,
};

export type JobEvent =
  | { type: "scan-progress"; payload: ScanProgress }
  | { type: "scan-finished"; payload: ScanFinished }
  | { type: "enroll-progress"; payload: EnrollProgress }
  | { type: "enroll-finished"; payload: EnrollFinished }
  | { type: "process-progress"; payload: ProcessProgress }
  | { type: "process-state"; payload: ProcessState }
  | { type: "process-finished"; payload: ProcessFinished }
  | { type: "export-progress"; payload: ExportProgress }
  | { type: "export-state"; payload: ExportState }
  | { type: "export-finished"; payload: ExportFinished }
  /** The person left the "done" screen to prepare another export. */
  | { type: "dismiss-export-result" }
  | { type: "engine-ready"; payload: EngineReady }
  | { type: "engine-fallback"; payload: EngineFallback }
  | { type: "root-unavailable"; payload: RootUnavailable }
  | { type: "backup-warning"; payload: BackupWarning }
  | { type: "job-error"; payload: JobError }
  /** The person just started a job (before the backend confirms with events). */
  | { type: "job-started"; job: JobKind }
  /** The job finished without an event of its own (matching returns directly). */
  | { type: "job-ended"; job: JobKind }
  /** State read back from the backend after a WebView reload. */
  | {
      type: "hydrate";
      runState: RunStateDto;
      job: JobKind | null;
      engine?: EngineInfo | null;
      exportState?: RunStateDto;
    }
  | { type: "dismiss-error" }
  | { type: "reset" };

export function reduceJob(state: JobState, event: JobEvent): JobState {
  switch (event.type) {
    case "job-started": {
      const fresh: JobState = { ...state, activeJob: event.job, error: null };
      switch (event.job) {
        case "scan":
          return { ...fresh, scan: null, scanResult: null };
        case "enroll":
          return { ...fresh, enroll: null, enrollResult: null };
        case "process":
          return {
            ...fresh,
            process: null,
            processResult: null,
            scanResult: null,
            engine: null,
            fellBack: false,
            unreachable: [],
            backupWarning: null,
            runState: state.runState === "idle" ? "starting" : state.runState,
          };
        case "match":
        case "privacy":
          return fresh;
        case "export":
          return {
            ...fresh,
            exportProgress: null,
            exportResult: null,
            exportState: state.exportState === "idle" ? "starting" : state.exportState,
          };
      }
    }
    case "job-ended":
      return state.activeJob === event.job ? { ...state, activeJob: null } : state;
    case "scan-progress":
      return { ...state, activeJob: "scan", scan: event.payload };
    case "scan-finished":
      return {
        ...state,
        activeJob: state.activeJob === "scan" ? null : state.activeJob,
        scan: null,
        scanResult: event.payload,
      };
    case "enroll-progress":
      return { ...state, activeJob: "enroll", enroll: event.payload };
    case "enroll-finished":
      return {
        ...state,
        activeJob: state.activeJob === "enroll" ? null : state.activeJob,
        enroll: null,
        enrollResult: event.payload.people,
      };
    case "process-state": {
      const runState = event.payload.state;
      if (runState === "idle") {
        return {
          ...state,
          runState,
          activeJob: state.activeJob === "process" ? null : state.activeJob,
          process: null,
        };
      }
      return { ...state, runState, activeJob: "process" };
    }
    case "process-progress":
      // A late event after the run ended must not bring a finished job back.
      if (state.activeJob !== "process" && state.runState === "idle") return state;
      return { ...state, activeJob: "process", process: event.payload };
    case "process-finished":
      return {
        ...state,
        runState: "idle",
        activeJob: state.activeJob === "process" ? null : state.activeJob,
        process: null,
        processResult: event.payload,
      };
    case "export-state": {
      const exportState = event.payload.state;
      if (exportState === "idle") {
        return {
          ...state,
          exportState,
          activeJob: state.activeJob === "export" ? null : state.activeJob,
          exportProgress: null,
        };
      }
      return { ...state, exportState, activeJob: "export" };
    }
    case "export-progress":
      // A late event after the export ended must not bring a finished job back.
      if (state.activeJob !== "export" && state.exportState === "idle") return state;
      return { ...state, activeJob: "export", exportProgress: event.payload };
    case "export-finished":
      return {
        ...state,
        exportState: "idle",
        activeJob: state.activeJob === "export" ? null : state.activeJob,
        exportProgress: null,
        exportResult: event.payload,
      };
    case "dismiss-export-result":
      return { ...state, exportResult: null };
    case "engine-ready":
      return {
        ...state,
        engine: event.payload.target === "dml" ? "gpu" : "cpu",
        fellBack: state.fellBack || Boolean(event.payload.fallbackReason),
      };
    case "engine-fallback":
      return { ...state, engine: "cpu", fellBack: true };
    case "root-unavailable":
      // Once per folder, but a reload of the window could repeat it: keep one entry each.
      return state.unreachable.some((root) => root.rootId === event.payload.rootId)
        ? state
        : { ...state, unreachable: [...state.unreachable, event.payload] };
    case "backup-warning":
      return { ...state, backupWarning: event.payload };
    case "job-error": {
      const wasActive = state.activeJob === event.payload.job;
      return {
        ...state,
        error: event.payload,
        activeJob: wasActive ? null : state.activeJob,
        runState: event.payload.job === "process" ? "idle" : state.runState,
        process: event.payload.job === "process" ? null : state.process,
        exportState: event.payload.job === "export" ? "idle" : state.exportState,
        exportProgress: event.payload.job === "export" ? null : state.exportProgress,
      };
    }
    case "hydrate": {
      const exportState = event.exportState ?? "idle";
      const processing = event.job === "process" || event.runState !== "idle";
      const exporting = event.job === "export" || exportState !== "idle";
      if (!processing && !exporting && event.job === null) return initialJobState;
      return {
        ...initialJobState,
        runState: event.runState,
        exportState,
        activeJob: processing ? "process" : exporting ? "export" : event.job,
        // The engine event fired before the reload; ask again so the panel can still name it.
        engine: processing && event.engine ? (event.engine.target === "dml" ? "gpu" : "cpu") : null,
        fellBack: processing && Boolean(event.engine?.fallbackReason),
      };
    }
    case "dismiss-error":
      return { ...state, error: null };
    case "reset":
      return initialJobState;
  }
}

type JobStore = JobState & { dispatch: (event: JobEvent) => void };

export const useJobStore = create<JobStore>((set) => ({
  ...initialJobState,
  dispatch: (event) => set((state) => reduceJob(state, event)),
}));

/** True while any background job holds the single job slot. */
export function isBusy(state: Pick<JobState, "activeJob" | "runState">): boolean {
  return state.activeJob !== null || state.runState !== "idle";
}
