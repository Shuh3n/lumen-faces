// Dev-only fake backend, used when the UI runs in a plain browser (no Tauri window).
// It implements the same `api` / `events` surface with invented data and a ~20 s simulated run,
// including one engine fallback and a few problem photos. Never imported by production code:
// see the dynamic import in main.tsx.
//
// Error injection: open the page with `?mock=enroll-error,scan-error,process-error,match-error`.
// Hardening states (M5), also as `?mock=` flags:
//   recovery         the project opens "repaired from a backup" (notice until dismissed)
//   drive            a second photo folder is unplugged: photos wait for it after the run
//   stuck            the run falls back to the processor because the engine got stuck
//   diskfull         the safety copy cannot be saved during the run (one calm warning)
//   notes            the scan reports repeated photos and photos that left their folder
//   purge-error      "Delete the face data" fails
//   report-error     "Save a report" fails
//   update-ask       first launch: the update-check question has not been answered yet
//   update           the update check is on and finds version 9.9.9
//   update-fail      opening the download page fails
import type { Event } from "@tauri-apps/api/event";

import {
  type Api,
  ApiError,
  type Backend,
  type Decisions,
  type EngineOptions,
  type EnrolledPerson,
  type Events,
  type ExportFailureDto,
  type ExportFinished,
  type ExportOptionsDto,
  type ExportProgress,
  type LastExportDto,
  type BackupWarning,
  type RootUnavailable,
  type WaitingRoot,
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
  type UpdateConsent,
} from "../api";
import { createMockReview } from "./review";

/** People nobody enrolled, as the fake backend finds them after sorting the faces. */
interface MockUnnamed {
  key: number;
  photoCount: number;
  faceCount: number;
}
const UNNAMED_SEED: MockUnnamed[] = [
  { key: 3, photoCount: 14, faceCount: 17 },
  { key: 21, photoCount: 9, faceCount: 9 },
  { key: 48, photoCount: 5, faceCount: 6 },
];
const UNIDENTIFIED_SEED = 17;

const letterOf = (index: number): string => {
  let n = index + 1;
  let out = "";
  while (n > 0) {
    out = String.fromCharCode(65 + ((n - 1) % 26)) + out;
    n = Math.floor((n - 1) / 26);
  }
  return out;
};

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
  rootUnavailable: channel<RootUnavailable>("root-unavailable"),
  backupWarning: channel<BackupWarning>("backup-warning"),
  exportProgress: channel<ExportProgress>("export-progress"),
  exportState: channel<{ state: RunStateDto }>("export-state"),
  exportFinished: channel<ExportFinished>("export-finished"),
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
  rootUnavailable: { listen: bus.rootUnavailable.listen },
  backupWarning: { listen: bus.backupWarning.listen },
  exportProgress: { listen: bus.exportProgress.listen },
  exportState: { listen: bus.exportState.listen },
  exportFinished: { listen: bus.exportFinished.listen },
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
  /** Low-power mode requested for the current run: slower, but the computer stays usable. */
  lowPower: boolean;
  timers: Array<ReturnType<typeof setTimeout> | ReturnType<typeof setInterval>>;
  rootsAdded: number;
  /** The project was repaired when it opened and the person has not seen the notice yet. */
  recovery: boolean;
  /** Photos that wait for the unplugged drive (flag `drive`). */
  waiting: number;
  unnamed: MockUnnamed[];
  unidentified: number;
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
  lowPower: false,
  timers: [],
  rootsAdded: 0,
  recovery: false,
  waiting: 0,
  unnamed: [],
  unidentified: 0,
};

// Off by default so the app opens straight to the start screen; flags turn the prompts on.
let updateConsent: UpdateConsent = flags.has("update-ask") ? "unanswered" : flags.has("update") ? "enabled" : "disabled";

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
    recovery: state.recovery ? { restoredAt: now - 3 * DAY } : null,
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
    lowPower: false,
    rootsAdded: 0,
    recovery: flags.has("recovery"),
    waiting: 0,
  });
  if (finished) {
    state.people = 12;
    state.roots = [{ id: 1, path: "D:\\Photos\\Camp 2026", label: "Camp 2026", available: true }];
    if (flags.has("drive")) {
      state.roots.push({ id: 2, path: "E:\\USB drive\\Camp 2026", label: "USB drive", available: false });
    }
    state.counts = { pending: 0, processing: 0, done: 594, failed: 3, missing: 2, unsupported: 1, total: 600 };
    state.decisions = { auto: 1412, review: 63, unknown: 91, manual: 0, rejected: 0 };
    state.unnamed = UNNAMED_SEED.map((group) => ({ ...group }));
    state.unidentified = UNIDENTIFIED_SEED;
  } else {
    state.unnamed = [];
    state.unidentified = 0;
    state.people = 0;
    state.roots = [];
    state.counts = noCounts;
    state.decisions = noDecisions;
  }
  review.reset({ people: state.people, review: state.decisions.review });
  Object.assign(exp, { state: "idle" as RunStateDto, done: 0, failed: 0, total: 0, last: null });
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
      duplicates: flags.has("notes") ? 4 : 0,
      stale: flags.has("notes") ? 2 : 0,
    });
  }, 400);
  state.timers.push(timer);
}

function emitProgress() {
  const rate = (state.usingCpu ? 20 : 30) / (state.lowPower ? 2 : 1);
  bus.processProgress.emit({
    processed: state.processed,
    total: TOTAL_PHOTOS,
    failed: state.failedSoFar,
    photosPerSecond: rate,
    etaSeconds: (TOTAL_PHOTOS - state.processed) / rate,
    lastError: state.failedSoFar > 0 ? "decode failed" : null,
  });
}

function waitingRoots(): WaitingRoot[] {
  const usb = state.roots.find((root) => !root.available);
  return state.waiting > 0 && usb ? [{ rootId: usb.id, label: usb.label, path: usb.path, photos: state.waiting }] : [];
}

function finishProcessing(stoppedEarly: boolean) {
  if (!stoppedEarly) {
    // With an unplugged drive, its photos stay waiting instead of being done.
    const waiting = state.roots.some((root) => !root.available) && flags.has("drive") ? 40 : 0;
    state.waiting = waiting;
    state.counts = {
      pending: waiting,
      processing: 0,
      done: 596 - waiting,
      failed: 2,
      missing: 1,
      unsupported: 1,
      total: TOTAL_PHOTOS,
    };
  }
  state.runState = "idle";
  state.job = null;
  bus.processState.emit({ state: "idle" });
  bus.processFinished.emit({ counts: { ...state.counts }, stoppedEarly, waiting: stoppedEarly ? [] : waitingRoots() });
}

let unplugNoticed = false;
let backupWarned = false;

function startTicking() {
  unplugNoticed = false;
  backupWarned = false;
  const timer = setInterval(() => {
    if (state.runState !== "running") return;
    state.processed = Math.min(TOTAL_PHOTOS, state.processed + (state.usingCpu ? 2 : 3) - (state.lowPower ? 1 : 0));
    if (state.processed >= 150 && state.failedSoFar < 1) state.failedSoFar = 1;
    if (state.processed >= 300 && state.failedSoFar < 2) state.failedSoFar = 2;
    if (state.processed >= 240 && !state.usingCpu) {
      state.usingCpu = true;
      bus.engineFallback.emit({ reason: flags.has("stuck") ? "stuck" : "device lost" });
    }
    if (state.processed >= 120 && flags.has("drive") && !unplugNoticed) {
      unplugNoticed = true;
      const usb = state.roots.find((root) => !root.available);
      if (usb) bus.rootUnavailable.emit({ rootId: usb.id, path: usb.path, label: usb.label });
    }
    if (state.processed >= 200 && flags.has("diskfull") && !backupWarned) {
      backupWarned = true;
      bus.backupWarning.emit({ code: "no_space" });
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

// ------------------------------------------------------------------ export

const EXPORT_FILES = 100; // one per tick: about 10 s
const EXPORT_FAILS_AT = 40;

interface MockExport {
  state: RunStateDto;
  outDir: string;
  options: ExportOptionsDto;
  done: number;
  failed: number;
  total: number;
  last: LastExportDto | null;
}

const exp: MockExport = {
  state: "idle",
  outDir: "",
  options: { folders: true, collages: false, zips: false, collageLayout: "a4", splitZips: false, personId: null, eventName: "" },
  done: 0,
  failed: 0,
  total: 0,
  last: null,
};

function exportCounts() {
  return { pending: exp.total - exp.done - exp.failed, done: exp.done, failed: exp.failed, total: exp.total };
}

function rememberExport(unfinished: boolean) {
  exp.last = {
    outDir: exp.outDir,
    options: { ...exp.options },
    counts: exportCounts(),
    unfinished,
    folderExists: true,
  };
}

function finishExport(stopped: boolean) {
  exp.state = "idle";
  state.job = null;
  rememberExport(stopped);
  const failures: ExportFailureDto[] =
    exp.failed > 0 ? [{ personName: "Lucia Diaz", kind: "file", reason: "originalMissing", count: exp.failed }] : [];
  bus.exportFinished.emit({ counts: exportCounts(), stopped, outDir: exp.outDir, failures });
  bus.exportState.emit({ state: "idle" });
}

function startExportTicking() {
  const timer = setInterval(() => {
    if (exp.state !== "running") return;
    if (exp.done + exp.failed >= exp.total) {
      clearInterval(timer);
      finishExport(false);
      return;
    }
    if (exp.done + exp.failed === EXPORT_FAILS_AT && exp.failed === 0) exp.failed = 1;
    else exp.done++;
    const left = exp.total - exp.done - exp.failed;
    bus.exportProgress.emit({
      done: exp.done + exp.failed,
      total: exp.total,
      failed: exp.failed,
      personName: ["Ana Perez", "Juan Gomez", "Lucia Diaz", "Mateo Ruiz"][Math.floor((exp.done / exp.total) * 4) % 4] ?? null,
      etaSeconds: (left * TICK_MS) / 1000,
    });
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
  async removeRoot(id) {
    requireProject();
    requireFree();
    state.roots = state.roots.filter((root) => root.id !== id);
    // The demo keeps one pool of photos: with no folder left there are no photos.
    if (state.roots.length === 0) state.counts = { ...noCounts };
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
  async addPerson(name, images) {
    requireProject();
    requireFree();
    if (name.trim() === "") fail("name_required", "Type a name for this person.");
    if (images.length === 0) fail("no_images", "Add at least one JPG or PNG photo of this person.");
    state.job = "enroll";
    if (!demoPhotos.has(name)) state.people += 1;
    demoPhotos.set(name, [...(demoPhotos.get(name) ?? []), ...images]);
    bus.enrollProgress.emit({ person: name, done: 0, total: 1 });
    later(600, () => {
      state.job = null;
      bus.enrollProgress.emit({ person: name, done: 1, total: 1 });
      bus.enrollFinished.emit({
        people: [
          {
            name,
            accepted: images.length,
            outcome: "enrolled",
            feedback: images.map((path) => ({ file: path.split(/[\\/]/).pop() ?? path, result: "accepted" })),
          },
        ],
      });
    });
    return null;
  },
  async updatePersonPhotos(name, add, remove) {
    requireProject();
    requireFree();
    const current = demoPhotos.get(name) ?? fail("person_not_found", "That person is no longer there.");
    const next = [...current.filter((p) => !remove.includes(p)), ...add.filter((p) => !current.includes(p))];
    if (next.length === 0) fail("last_photo", "Each person needs at least one photo.");
    demoPhotos.set(name, next);
    if (add.length === 0) return null;
    state.job = "enroll";
    bus.enrollProgress.emit({ person: name, done: 0, total: 1 });
    later(600, () => {
      state.job = null;
      bus.enrollProgress.emit({ person: name, done: 1, total: 1 });
      bus.enrollFinished.emit({
        people: [{ name, accepted: add.length, outcome: "enrolled", feedback: [] }],
      });
    });
    return null;
  },
  async peoplePhotos() {
    requireProject();
    return [...demoPhotos].map(([name, photos], index) => ({ id: 1000 + index, name, photos }));
  },
  async previewImage(path, longSide) {
    await wait(120);
    return demoPicture(path, longSide);
  },
  async openProjectFolder() {
    requireProject();
    return null;
  },
  async startProcessing(options: EngineOptions | null = null) {
    requireProject();
    requireFree();
    if (flags.has("process-error")) {
      fail("models_missing", "Lumen's recognition files are missing. Reinstall the app and try again.");
    }
    state.job = "process";
    state.runState = "starting";
    state.waiting = 0;
    state.processed = state.counts.total - state.counts.pending;
    state.failedSoFar = 0;
    state.usingCpu = false;
    state.lowPower = options?.lowPower === true;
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
  async exportPreview(options) {
    requireProject();
    await wait(250);
    const everyone = await review.api.peopleList();
    const chosen = options.personId == null ? everyone : everyone.filter((person) => person.id === options.personId);
    const named = chosen.map((person) => ({ personId: person.id, name: person.name, photoCount: person.photoCount }));
    const spanish = (options.language ?? "").startsWith("es");
    const others = [
      ...state.unnamed.map((group, i) => ({
        personId: -(i + 2),
        name: `${spanish ? "Persona" : "Person"} ${letterOf(i)}`,
        photoCount: group.photoCount,
      })),
      ...(options.includeUnidentified === true && state.unidentified > 0
        ? [{ personId: -1, name: spanish ? "Sin identificar" : "Unidentified", photoCount: state.unidentified }]
        : []),
    ].filter((person) => options.personId == null || options.personId === person.personId);
    const people = [...named, ...others];
    return {
      people,
      photoCount: people.reduce((sum, person) => sum + person.photoCount, 0),
      toCheck: state.decisions.review,
    };
  },
  async startExport(outDir, options) {
    requireProject();
    requireFree();
    if (!options.folders && !options.collages && !options.zips) {
      fail("nothing_to_export", "Choose at least one thing to prepare.");
    }
    const sameAsLast =
      exp.last?.unfinished === true &&
      exp.last.outDir === outDir &&
      JSON.stringify(exp.last.options) === JSON.stringify(options);
    if (!sameAsLast) Object.assign(exp, { done: 0, failed: 0, total: EXPORT_FILES });
    Object.assign(exp, { outDir, options: { ...options }, state: "starting" as RunStateDto });
    state.job = "export";
    rememberExport(true);
    bus.exportState.emit({ state: "starting" });
    later(600, () => {
      exp.state = "running";
      bus.exportState.emit({ state: "running" });
      startExportTicking();
    });
    return null;
  },
  async pauseExport() {
    if (exp.state !== "running") fail("not_running", "Nothing is running right now.");
    exp.state = "paused";
    bus.exportState.emit({ state: "paused" });
    return null;
  },
  async resumeExport() {
    if (exp.state !== "paused") fail("not_running", "Nothing is paused right now.");
    exp.state = "running";
    bus.exportState.emit({ state: "running" });
    return null;
  },
  async stopExport() {
    if (exp.state === "idle") fail("not_running", "Nothing is running right now.");
    exp.state = "stopping";
    bus.exportState.emit({ state: "stopping" });
    later(700, () => {
      state.timers.forEach(clearInterval);
      finishExport(true);
    });
    return null;
  },
  async exportState() {
    return exp.state;
  },
  async lastExport() {
    return exp.last ? { ...exp.last, counts: { ...exp.last.counts } } : null;
  },
  async openFolder() {
    return null;
  },
  async dismissRecoveryNotice() {
    state.recovery = false;
    return null;
  },
  async updateConsent() {
    return updateConsent;
  },
  async setUpdateConsent(enabled: boolean) {
    updateConsent = enabled ? "enabled" : "disabled";
    return null;
  },
  async checkForUpdate() {
    if (updateConsent !== "enabled" || !flags.has("update")) return null;
    return { version: "9.9.9", notes: "Faster searches.\nA calmer review screen.\nSmall fixes." };
  },
  async openDownloadPage() {
    if (flags.has("update-fail")) fail("cannot_open_page", "Lumen could not open your browser.");
    return null;
  },
  async purgeBiometrics() {
    requireProject();
    requireFree();
    state.job = "privacy";
    await wait(1200);
    state.job = null;
    if (flags.has("purge-error")) {
      fail("files", "Lumen could not read or write a folder. Check that the drive is connected and try again.");
    }
    const purged = review.purge();
    state.decisions = { auto: 0, review: 0, unknown: 0, manual: 0, rejected: 0 };
    state.unnamed = [];
    state.unidentified = 0;
    return {
      faces: Math.max(purged.faces, 1520),
      referencePhotos: 48,
      backupsRemoved: 3,
      thumbnailsRemoved: 210,
      freshBackup: true,
    };
  },
  async unnamedPeople() {
    requireProject();
    await wait(300);
    return {
      people: state.unnamed.map((group, i) => ({
        key: group.key,
        letter: letterOf(i),
        photoCount: group.photoCount,
        faceCount: group.faceCount,
        representativeFaceId: group.key,
      })),
      unidentifiedPhotos: state.unidentified,
    };
  },
  async nameUnnamedPerson(key, name) {
    requireProject();
    requireFree();
    const clean = name.trim();
    if (clean === "") fail("name_required", "Type a name for this person.");
    const group = state.unnamed.find((candidate) => candidate.key === key);
    if (!group) fail("unnamed_not_found", "Lumen sorted these photos again and that group changed.");
    state.job = "match";
    await wait(900);
    state.job = null;
    state.unnamed = state.unnamed.filter((candidate) => candidate.key !== key);
    state.people += 1;
    const personId = review.addPerson(clean, group?.photoCount ?? 0);
    const { auto, review: toCheck, unknown } = state.decisions;
    const moved = group?.faceCount ?? 0;
    state.decisions = { ...state.decisions, auto: auto + moved, unknown: Math.max(0, unknown - moved) };
    return {
      personId,
      matching: { auto: auto + moved, review: toCheck, unknown: Math.max(0, unknown - moved) },
    };
  },
  async deletePerson(personId) {
    requireProject();
    requireFree();
    if (personId >= 1000) {
      const name = [...demoPhotos.keys()][personId - 1000];
      if (name === undefined) fail("person_not_found", "That person is no longer in the project.");
      state.job = "privacy";
      await wait(600);
      state.job = null;
      demoPhotos.delete(name);
      state.people = Math.max(0, state.people - 1);
      const { auto, review: toCheck, unknown } = state.decisions;
      return { referencePhotos: 3, facesReleased: 0, matching: { auto, review: toCheck, unknown } };
    }
    const known = (await review.api.peopleList()).some((person) => person.id === personId);
    if (!known) fail("person_not_found", "That person is no longer in the project.");
    state.job = "privacy";
    await wait(800);
    state.job = null;
    const released = review.removePerson(personId);
    state.people = Math.max(0, state.people - 1);
    const { auto, review: toCheck, unknown } = state.decisions;
    return {
      referencePhotos: 4,
      facesReleased: released.releasedFaces,
      matching: { auto, review: toCheck, unknown },
    };
  },
  async saveDiagnostics() {
    requireProject();
    await wait(700);
    if (flags.has("report-error")) fail("files", "Lumen could not read or write a folder.");
    return null;
  },
  async runMatch() {
    requireProject();
    requireFree();
    await wait(900);
    if (flags.has("match-error")) fail("database", "Lumen could not save the results. Please try again.");
    if (state.people === 0) fail("no_people_folders", "Add the people first, so Lumen has someone to look for.");
    state.decisions = { auto: 412, review: 63, unknown: 41, manual: 0, rejected: 0 };
    state.unnamed = UNNAMED_SEED.map((group) => ({ ...group }));
    state.unidentified = UNIDENTIFIED_SEED;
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

/** Reference photos by person name, so the demo can list them back. */
const demoPhotos = new Map<string, string[]>();

/** A flat coloured picture with the file's first letters: enough to tell photos apart. */
function demoPicture(path: string, size: number): string {
  const file = path.split(/[\\/]/).pop() ?? path;
  const hue = [...file].reduce((sum, ch) => sum + ch.charCodeAt(0), 0) % 360;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 100 100"><rect width="100" height="100" fill="hsl(${hue},45%,38%)"/><circle cx="50" cy="40" r="16" fill="hsl(${hue},40%,70%)"/><rect x="24" y="62" width="52" height="30" rx="15" fill="hsl(${hue},40%,70%)"/><text x="50" y="97" font-size="9" text-anchor="middle" fill="white">${file.slice(0, 14)}</text></svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

const backend: Backend = {
  api: mockApi,
  events,
  thumbUrl: review.thumbUrl,
  pickFolder: async () => {
    await wait(250);
    return FOLDERS[pickerCalls++ % FOLDERS.length] ?? null;
  },
  pickImages: async () => {
    await wait(250);
    return ["C:\\Users\\Demo\\Pictures\\retrato-1.jpg", "C:\\Users\\Demo\\Pictures\\retrato-2.jpg", "C:\\Users\\Demo\\Pictures\\retrato-3.png"];
  },
  // A browser never reveals the real path of a dropped file, so the demo uses the file names.
  listenFileDrops: async ({ onHover, onDrop }) => {
    const over = (e: DragEvent) => {
      e.preventDefault();
      onHover(true);
    };
    const leave = () => onHover(false);
    const drop = (e: DragEvent) => {
      e.preventDefault();
      onHover(false);
      onDrop(Array.from(e.dataTransfer?.files ?? []).map((f) => `C:\\Users\\Demo\\Pictures\\${f.name}`));
    };
    window.addEventListener("dragover", over);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragover", over);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  },
  pickSaveFile: async (_title, defaultName) => {
    await wait(250);
    return `C:\\Users\\Demo\\Desktop\\${defaultName}`;
  },
};

export function installMock(): void {
  installBackend(backend);
}
