import { create } from "zustand";

import type {
  EngineFallback,
  EngineInfo,
  EngineReady,
  EnrolledPerson,
  EnrollFinished,
  EnrollProgress,
  JobError,
  JobKind,
  ProcessFinished,
  ProcessProgress,
  ProcessState,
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
  /** Which engine is in use, once the models are loaded. */
  engine: "gpu" | "cpu" | null;
  /** True when the graphics card was given up on. A calm notice, not an error. */
  fellBack: boolean;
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
  engine: null,
  fellBack: false,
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
  | { type: "engine-ready"; payload: EngineReady }
  | { type: "engine-fallback"; payload: EngineFallback }
  | { type: "job-error"; payload: JobError }
  /** The person just started a job (before the backend confirms with events). */
  | { type: "job-started"; job: JobKind }
  /** The job finished without an event of its own (matching returns directly). */
  | { type: "job-ended"; job: JobKind }
  /** State read back from the backend after a WebView reload. */
  | { type: "hydrate"; runState: RunStateDto; job: JobKind | null; engine?: EngineInfo | null }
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
            runState: state.runState === "idle" ? "starting" : state.runState,
          };
        case "match":
          return fresh;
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
    case "engine-ready":
      return {
        ...state,
        engine: event.payload.target === "dml" ? "gpu" : "cpu",
        fellBack: state.fellBack || Boolean(event.payload.fallbackReason),
      };
    case "engine-fallback":
      return { ...state, engine: "cpu", fellBack: true };
    case "job-error": {
      const wasActive = state.activeJob === event.payload.job;
      return {
        ...state,
        error: event.payload,
        activeJob: wasActive ? null : state.activeJob,
        runState: event.payload.job === "process" ? "idle" : state.runState,
        process: event.payload.job === "process" ? null : state.process,
      };
    }
    case "hydrate": {
      const processing = event.job === "process" || event.runState !== "idle";
      if (!processing && event.job === null) return initialJobState;
      return {
        ...initialJobState,
        runState: event.runState,
        activeJob: processing ? "process" : event.job,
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
