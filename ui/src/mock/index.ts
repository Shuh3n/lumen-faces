// Dev-only fake backend, used when the UI runs in a plain browser (no Tauri window).
// It implements the same `api` / `events` surface with invented data and a ~20 s simulated run,
// including one engine fallback and a few problem photos. Never imported by production code:
// see the dynamic import in main.tsx.
//
// Error injection: open the page with `?mock=enroll-error,scan-error,process-error,match-error`.
import type { Event } from "@tauri-apps/api/event";

import {
  type Api,
  ApiError,
  type Backend,
  type Decisions,
  type EnrolledPerson,
  type Events,
  installBackend,
  type JobError,
  type JobKind,
  type PhotoCounts,
  type ProcessFinished,
  type ProcessProgress,
  type RecentProject,
  type RootInfo,
  type RunStateDto,
  type ScanFinished,
} from "../api";
import { createMockReview } from "./review";

const TOTAL_PHOTOS = 600;
const TICK_MS = 100;
const DAY = 86_400;

// ------------------------------------------------------------------ events

function channel<T>(name: string) {
  const handlers = new Set<(event: Event<T>) => void>();
  return {
    emit(payload: T) {
      const event = { event: name, id: 0, payload } as Event<T>;
      handlers.forEach((handler) => handler(event));
    },
    listen: (callback: (event: Event<T>) => void): Promise<() => void> => {
      handlers.add(callback);
      return Promise.resolve(() => {
        handlers.delete(callback);
      });
    },
  };
}

const bus = {
  scanProgress: channel<{ found: number; hashed: number }>("scan-progress"),
  scanFinished: channel<ScanFinished>("scan-finished"),
  enrollProgress: channel<{ person: string; done: number; total: number }>("enroll-progress"),
  enrollFinished: channel<{ people: EnrolledPerson[] }>("enroll-finished"),
  processProgress: channel<ProcessProgress>("process-progress"),
  processState: channel<{ state: RunStateDto }>("process-state"),
  processFinished: channel<ProcessFinished>("process-finished"),
  engineReady: channel<{ target: string; fallbackReason?: string | null }>("engine-ready"),
  engineFallback: channel<{ reason: string }>("engine-fallback"),
  jobError: channel<JobError>("job-error"),
};

const events: Events = {
  scanProgress: { listen: bus.scanProgress.listen },
  scanFinished: { listen: bus.scanFinished.listen },
  enrollProgress: { listen: bus.enrollProgress.listen },
  enrollFinished: { listen: bus.enrollFinished.listen },
  processProgress: { listen: bus.processProgress.listen },
  processState: { listen: bus.processState.listen },
  processFinished: { listen: bus.processFinished.listen },
  engineReady: { listen: bus.engineReady.listen },
  engineFallback: { listen: bus.engineFallback.listen },
  jobError: { listen: bus.jobError.listen },
};

// ------------------------------------------------------------------- state

const flags = new Set(new URLSearchParams(globalThis.location?.search ?? "").get("mock")?.split(",") ?? []);

const review = createMockReview({
  decisions: () => state.decisions,
  setDecisions: (next) => {
    state.decisions = next;
  },
});

const noCounts: PhotoCounts = { pending: 0, processing: 0, done: 0, failed: 0, missing: 0, unsupported: 0, total: 0 };
const noDecisions: Decisions = { auto: 0, review: 0, unknown: 0, manual: 0, rejected: 0 };

interface MockState {
  open: boolean;
  name: string;
  dir: string;
  roots: RootInfo[];
  counts: PhotoCounts;
  people: number;
  decisions: Decisions;
  runState: RunStateDto;
  job: JobKind | null;
  processed: number;
  failedSoFar: number;
  usingCpu: boolean;
  timers: Array<ReturnType<typeof setTimeout> | ReturnType<typeof setInterval>>;
  rootsAdded: number;
}

const state: MockState = {
  open: false,
  name: "",
  dir: "",
  roots: [],
  counts: noCounts,
  people: 0,
  decisions: noDecisions,
  runState: "idle",
  job: null,
  processed: 0,
  failedSoFar: 0,
  usingCpu: false,
  timers: [],
  rootsAdded: 0,
};

const now = Math.floor(Date.now() / 1000);
let recent: RecentProject[] = [
  { dir: "C:\\Users\\Demo\\Camp 2026", name: "Camp 2026", lastOpened: now - 2 * DAY, exists: true },
  { dir: "D:\\Events\\Youth retreat", name: "Youth retreat", lastOpened: now - 40 * DAY, exists: true },
  { dir: "E:\\USB drive\\Old event", name: "Old event", lastOpened: now - 200 * DAY, exists: false },
];

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
const lastSegment = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
const fail = (code: string, message: string): never => {
  throw new ApiError({ code, message });
};
const requireProject = () => {
  if (!state.open) fail("no_project", "Open or create a project first.");
};
const requireFree = () => {
  if (state.job !== null || state.runState !== "idle") {
    fail("busy", "Another task is still running.");
  }
};
const later = (ms: number, action: () => void) => {
  state.timers.push(setTimeout(action, ms));
};

function summary() {
  return {
    name: state.name,
    dir: state.dir,
    counts: { ...state.counts },
    peopleCount: state.people,
    decisions: { ...state.decisions },
    activeModel: null,
    roots: state.roots.map((root) => ({ ...root })),
  };
}

function resetProject(dir: string, finished: boolean) {
  state.timers.forEach((timer) => {
    clearTimeout(timer);
    clearInterval(timer);
  });
  state.timers = [];
  Object.assign(state, {
    open: true,
    dir,
    name: lastSegment(dir),
    runState: "idle" as RunStateDto,
    job: null,
    processed: 0,
    failedSoFar: 0,
    usingCpu: false,
    rootsAdded: 0,
  });
  if (finished) {
    state.people = 12;
    state.roots = [{ id: 1, path: "D:\\Photos\\Camp 2026", label: "Camp 2026", available: true }];
    state.counts = { pending: 0, processing: 0, done: 594, failed: 3, missing: 2, unsupported: 1, total: 600 };
    state.decisions = { auto: 1412, review: 63, unknown: 91, manual: 0, rejected: 0 };
  } else {
    state.people = 0;
    state.roots = [];
    state.counts = noCounts;
    state.decisions = noDecisions;
  }
  review.reset({ people: state.people, review: state.decisions.review });
  recent = [
    { dir, name: state.name, lastOpened: Math.floor(Date.now() / 1000), exists: true },
    ...recent.filter((project) => project.dir !== dir),
  ];
}

// -------------------------------------------------------------- simulations

function simulateEnroll() {
  const people = ["001 Ana Perez", "002 Juan Gomez", "003 Lucia Diaz", "004 Mateo Ruiz", "005 Sofia Mora", "006 Pablo Vega"];
  state.job = "enroll";
  let done = 0;
  const timer = setInterval(() => {
    if (done < people.length) {
      bus.enrollProgress.emit({ person: people[done] ?? "", done, total: people.length });
      done++;
      return;
    }
    clearInterval(timer);
    state.job = null;
    state.people = 5;
    const result: EnrolledPerson[] = [
      { name: "001 Ana Perez", accepted: 4, outcome: "enrolled", feedback: [] },
      { name: "002 Juan Gomez", accepted: 3, outcome: "enrolled", feedback: [{ file: "04.jpg", result: "tooSmall" }] },
      { name: "003 Lucia Diaz", accepted: 5, outcome: "enrolled", feedback: [] },
      { name: "004 Mateo Ruiz", accepted: 0, outcome: "noUsablePhoto", feedback: [
        { file: "01.jpg", result: "noFace" },
        { file: "02.jpg", result: "multipleFaces", faces: 3 },
        { file: "03.jpg", result: "tooSmall" },
      ] },
      { name: "005 Sofia Mora", accepted: 4, outcome: "enrolled", feedback: [{ file: "05.jpg", result: "unreadable" }] },
      { name: "006 Pablo Vega", accepted: 4, outcome: "alreadyEnrolled", feedback: [] },
    ];
    bus.enrollFinished.emit({ people: result });
  }, 450);
  state.timers.push(timer);
}

function simulateScan(found: number, unavailable: string[]) {
  state.job = "scan";
  let step = 0;
  const steps = 5;
  const timer = setInterval(() => {
    step++;
    if (step < steps) {
      const n = Math.round((found * step) / steps);
      bus.scanProgress.emit({ found: n, hashed: Math.round(n * 0.7) });
      return;
    }
    clearInterval(timer);
    state.job = null;
    state.counts = {
      ...state.counts,
      pending: state.counts.pending + found,
      total: state.counts.total + found,
    };
    bus.scanFinished.emit({
      inserted: found,
      unchanged: 0,
      moved: 0,
      reappeared: 0,
      missing: 0,
      files: found,
      unreadable: 0,
      unavailableRoots: unavailable,
    });
  }, 400);
  state.timers.push(timer);
}

function emitProgress() {
  const rate = state.usingCpu ? 20 : 30;
  bus.processProgress.emit({
    processed: state.processed,
    total: TOTAL_PHOTOS,
    failed: state.failedSoFar,
    photosPerSecond: rate,
    etaSeconds: (TOTAL_PHOTOS - state.processed) / rate,
    lastError: state.failedSoFar > 0 ? "decode failed" : null,
  });
}

function finishProcessing(stoppedEarly: boolean) {
  if (!stoppedEarly) {
    state.counts = { pending: 0, processing: 0, done: 596, failed: 2, missing: 1, unsupported: 1, total: TOTAL_PHOTOS };
  }
  state.runState = "idle";
  state.job = null;
  bus.processState.emit({ state: "idle" });
  bus.processFinished.emit({ counts: { ...state.counts }, stoppedEarly });
}

function startTicking() {
  const timer = setInterval(() => {
    if (state.runState !== "running") return;
    state.processed = Math.min(TOTAL_PHOTOS, state.processed + (state.usingCpu ? 2 : 3));
    if (state.processed >= 150 && state.failedSoFar < 1) state.failedSoFar = 1;
    if (state.processed >= 300 && state.failedSoFar < 2) state.failedSoFar = 2;
    if (state.processed >= 240 && !state.usingCpu) {
      state.usingCpu = true;
      bus.engineFallback.emit({ reason: "device lost" });
    }
    state.counts = {
      ...state.counts,
      pending: TOTAL_PHOTOS - state.processed,
      done: state.processed - state.failedSoFar,
      failed: state.failedSoFar,
    };
    emitProgress();
    if (state.processed >= TOTAL_PHOTOS) {
      clearInterval(timer);
      finishProcessing(false);
    }
  }, TICK_MS);
  state.timers.push(timer);
}

// --------------------------------------------------------------------- api

const mockApi: Api = {
  ...review.api,
  async createProject(dir) {
    await wait(500);
    resetProject(dir, false);
    return summary();
  },
  async openProject(dir) {
    await wait(500);
    resetProject(dir, dir.includes("Camp 2026"));
    return summary();
  },
  async closeProject() {
    requireFree();
    state.open = false;
    return null;
  },
  async recentProjects() {
    return recent.map((project) => ({ ...project }));
  },
  async projectSummary() {
    requireProject();
    return summary();
  },
  async listRoots() {
    requireProject();
    return state.roots.map((root) => ({ ...root }));
  },
  async addRoot(path) {
    requireProject();
    requireFree();
    await wait(300);
    state.rootsAdded++;
    // The second folder simulates an unplugged drive.
    const root: RootInfo = {
      id: state.roots.length + 1,
      path,
      label: lastSegment(path),
      available: state.rootsAdded !== 2,
    };
    state.roots = [...state.roots, root];
    return root;
  },
  async remapRoot(id, path) {
    requireProject();
    state.roots = state.roots.map((root) =>
      root.id === id ? { ...root, path, label: lastSegment(path), available: true } : root,
    );
    return null;
  },
  async scan() {
    requireProject();
    requireFree();
    if (flags.has("scan-error")) {
      fail("files", "Some photo folders could not be read. Check that the drive is plugged in and try again.");
    }
    const unavailable = state.roots.filter((root) => !root.available).map((root) => root.label);
    const alreadyScanned = state.counts.total > 0;
    simulateScan(alreadyScanned ? 0 : TOTAL_PHOTOS, unavailable);
    return null;
  },
  async enrollFolder() {
    requireProject();
    requireFree();
    if (flags.has("enroll-error")) {
      fail("no_people_folders", "No people folders were found there. Choose the folder that contains one folder per person.");
    }
    simulateEnroll();
    return null;
  },
  async startProcessing() {
    requireProject();
    requireFree();
    if (flags.has("process-error")) {
      fail("models_missing", "Lumen's recognition files are missing. Reinstall the app and try again.");
    }
    state.job = "process";
    state.runState = "starting";
    state.processed = state.counts.total - state.counts.pending;
    state.failedSoFar = 0;
    state.usingCpu = false;
    bus.processState.emit({ state: "starting" });
    later(700, () => {
      state.runState = "running";
      bus.engineReady.emit({ target: "dml" });
      bus.processState.emit({ state: "running" });
      startTicking();
    });
    return null;
  },
  async pauseProcessing() {
    if (state.runState !== "running") fail("not_running", "Nothing is running right now.");
    state.runState = "paused";
    bus.processState.emit({ state: "paused" });
    return null;
  },
  async resumeProcessing() {
    if (state.runState !== "paused") fail("not_running", "Nothing is paused right now.");
    state.runState = "running";
    bus.processState.emit({ state: "running" });
    return null;
  },
  async stopProcessing() {
    if (state.runState === "idle") fail("not_running", "Nothing is running right now.");
    state.runState = "stopping";
    bus.processState.emit({ state: "stopping" });
    later(900, () => {
      state.timers.forEach(clearInterval);
      finishProcessing(true);
    });
    return null;
  },
  async runState() {
    return state.runState;
  },
  async engineStatus() {
    if (state.job !== "process" || state.runState === "idle" || state.runState === "starting") return null;
    return state.usingCpu
      ? { target: "cpu", fallbackReason: "device lost" }
      : { target: "dml", fallbackReason: null };
  },
  async currentJob() {
    return state.job;
  },
  async runMatch() {
    requireProject();
    requireFree();
    await wait(900);
    if (flags.has("match-error")) fail("database", "Lumen could not save the results. Please try again.");
    if (state.people === 0) fail("no_people_folders", "Add the people first, so Lumen has someone to look for.");
    state.decisions = { auto: 412, review: 63, unknown: 41, manual: 0, rejected: 0 };
    review.reset({ people: state.people, review: 63 });
    return { auto: 412, review: 63, unknown: 41 };
  },
};

let pickerCalls = 0;
const FOLDERS = [
  "C:\\Users\\Demo\\Camp 2026",
  "C:\\Users\\Demo\\Camp 2026\\People",
  "D:\\Photos\\Camp 2026",
  "E:\\USB drive\\More photos",
];

const backend: Backend = {
  api: mockApi,
  events,
  thumbUrl: review.thumbUrl,
  pickFolder: async () => {
    await wait(250);
    return FOLDERS[pickerCalls++ % FOLDERS.length] ?? null;
  },
};

export function installMock(): void {
  installBackend(backend);
}
