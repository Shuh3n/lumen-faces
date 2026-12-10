import { describe, expect, it } from "vitest";

import { initialJobState, type JobEvent, type JobState, reduceJob } from "./job-store";

const run = (events: JobEvent[], from: JobState = initialJobState): JobState =>
  events.reduce(reduceJob, from);

const counts = { pending: 0, processing: 0, done: 3, failed: 0, missing: 0, unsupported: 0, total: 3 };

describe("reduceJob", () => {
  it("marks a job active as soon as the person starts it, clearing old results", () => {
    const before = run([
      { type: "job-error", payload: { job: "scan", error: { code: "x", message: "old" } } },
    ]);
    const state = reduceJob(before, { type: "job-started", job: "scan" });
    expect(state.activeJob).toBe("scan");
    expect(state.error).toBeNull();
  });

  it("tracks scan progress and finishes the job", () => {
    const state = run([
      { type: "job-started", job: "scan" },
      { type: "scan-progress", payload: { found: 10, hashed: 4 } },
    ]);
    expect(state.scan).toEqual({ found: 10, hashed: 4 });
    const done = reduceJob(state, {
      type: "scan-finished",
      payload: {
        inserted: 10, unchanged: 0, moved: 0, reappeared: 0, missing: 0,
        files: 10, unreadable: 0, unavailableRoots: [], duplicates: 0, stale: 0,
      },
    });
    expect(done.activeJob).toBeNull();
    expect(done.scan).toBeNull();
    expect(done.scanResult?.inserted).toBe(10);
  });

  it("clears the stale scan result when processing starts", () => {
    const state = run([
      { type: "job-started", job: "scan" },
      {
        type: "scan-finished",
        payload: {
          inserted: 5, unchanged: 0, moved: 0, reappeared: 0, missing: 0,
          files: 5, unreadable: 0, unavailableRoots: [], duplicates: 0, stale: 0,
        },
      },
      { type: "job-started", job: "process" },
    ]);
    expect(state.scanResult).toBeNull();
  });

  it("tracks enrollment progress and keeps the per-person results", () => {
    const state = run([
      { type: "job-started", job: "enroll" },
      { type: "enroll-progress", payload: { person: "Ana", done: 1, total: 4 } },
    ]);
    expect(state.enroll).toEqual({ person: "Ana", done: 1, total: 4 });
    const done = reduceJob(state, {
      type: "enroll-finished",
      payload: { people: [{ name: "Ana", accepted: 3, outcome: "enrolled", feedback: [] }] },
    });
    expect(done.activeJob).toBeNull();
    expect(done.enroll).toBeNull();
    expect(done.enrollResult).toHaveLength(1);
  });

  it("follows the processing run state and progress", () => {
    const state = run([
      { type: "job-started", job: "process" },
      { type: "process-state", payload: { state: "running" } },
      { type: "process-progress", payload: { processed: 5, total: 10, failed: 1 } },
    ]);
    expect(state.runState).toBe("running");
    expect(state.activeJob).toBe("process");
    expect(state.process).toMatchObject({ processed: 5, total: 10, failed: 1 });

    const paused = reduceJob(state, { type: "process-state", payload: { state: "paused" } });
    expect(paused.runState).toBe("paused");
    expect(paused.activeJob).toBe("process");
  });

  it("goes back to idle when processing finishes and remembers how it ended", () => {
    const state = run([
      { type: "process-state", payload: { state: "running" } },
      { type: "process-progress", payload: { processed: 3, total: 3, failed: 0 } },
      { type: "process-state", payload: { state: "idle" } },
      { type: "process-finished", payload: { counts, stoppedEarly: false, waiting: [] } },
    ]);
    expect(state.runState).toBe("idle");
    expect(state.activeJob).toBeNull();
    expect(state.process).toBeNull();
    expect(state.processResult).toEqual({ counts, stoppedEarly: false, waiting: [] });
  });

  it("ignores a late progress event once the run is idle", () => {
    const state = run([
      { type: "process-state", payload: { state: "idle" } },
      { type: "process-progress", payload: { processed: 3, total: 3, failed: 0 } },
    ]);
    expect(state.process).toBeNull();
    expect(state.activeJob).toBeNull();
  });

  it("notes which engine is in use and that a fallback happened, without an error", () => {
    const gpu = run([{ type: "engine-ready", payload: { target: "dml" } }]);
    expect(gpu.engine).toBe("gpu");
    expect(gpu.fellBack).toBe(false);

    const fallback = reduceJob(gpu, { type: "engine-fallback", payload: { reason: "device lost" } });
    expect(fallback.engine).toBe("cpu");
    expect(fallback.fellBack).toBe(true);
    expect(fallback.error).toBeNull();

    const cpuWithReason = run([
      { type: "engine-ready", payload: { target: "cpu", fallbackReason: "no gpu" } },
    ]);
    expect(cpuWithReason.engine).toBe("cpu");
    expect(cpuWithReason.fellBack).toBe(true);
  });

  it("resets engine notes when a new run starts", () => {
    const state = run([
      { type: "engine-fallback", payload: { reason: "x" } },
      { type: "job-started", job: "process" },
    ]);
    expect(state.fellBack).toBe(false);
    expect(state.engine).toBeNull();
  });

  it("stores a job error, frees the job and returns processing to idle", () => {
    const state = run([
      { type: "job-started", job: "process" },
      { type: "process-state", payload: { state: "running" } },
      {
        type: "job-error",
        payload: { job: "process", error: { code: "engine_failed", message: "The engine could not start." } },
      },
    ]);
    expect(state.error).toEqual({
      job: "process",
      error: { code: "engine_failed", message: "The engine could not start." },
    });
    expect(state.activeJob).toBeNull();
    expect(state.runState).toBe("idle");
  });

  it("keeps another job active when a different job reports an error", () => {
    const state = run([
      { type: "job-started", job: "scan" },
      { type: "job-error", payload: { job: "enroll", error: { code: "x", message: "m" } } },
    ]);
    expect(state.activeJob).toBe("scan");
  });

  it("can dismiss the error", () => {
    const state = run([
      { type: "job-error", payload: { job: "scan", error: { code: "x", message: "m" } } },
      { type: "dismiss-error" },
    ]);
    expect(state.error).toBeNull();
  });

  it("restores a live job after a WebView reload", () => {
    const state = run([{ type: "hydrate", runState: "running", job: "process" }]);
    expect(state.activeJob).toBe("process");
    expect(state.runState).toBe("running");

    const scan = run([{ type: "hydrate", runState: "idle", job: "scan" }]);
    expect(scan.activeJob).toBe("scan");

    const nothing = run([{ type: "hydrate", runState: "idle", job: null }]);
    expect(nothing).toEqual(initialJobState);
  });

  it("restores which engine a live run is using, and whether it fell back", () => {
    const gpu = run([
      { type: "hydrate", runState: "running", job: "process", engine: { target: "dml", fallbackReason: null } },
    ]);
    expect(gpu.engine).toBe("gpu");
    expect(gpu.fellBack).toBe(false);

    const cpu = run([
      { type: "hydrate", runState: "running", job: "process", engine: { target: "cpu", fallbackReason: "device lost" } },
    ]);
    expect(cpu.engine).toBe("cpu");
    expect(cpu.fellBack).toBe(true);

    const none = run([{ type: "hydrate", runState: "running", job: "process", engine: null }]);
    expect(none.engine).toBeNull();
  });

  it("treats a paused run as the processing job even without a reported job", () => {
    const state = run([{ type: "hydrate", runState: "paused", job: null }]);
    expect(state.activeJob).toBe("process");
  });

  it("resets everything when the project closes", () => {
    const state = run([
      { type: "process-state", payload: { state: "running" } },
      { type: "reset" },
    ]);
    expect(state).toEqual(initialJobState);
  });
});

describe("reduceJob: export", () => {
  const progress = { done: 3, total: 10, failed: 0, personName: "Ana", etaSeconds: 20 };
  const finished = {
    counts: { pending: 0, done: 10, failed: 0, total: 10 },
    stopped: false,
    outDir: "D:\Fotos",
    failures: [],
  };

  it("takes the job slot while it starts and shows the first progress", () => {
    const starting = run([{ type: "job-started", job: "export" }]);
    expect(starting).toMatchObject({ activeJob: "export", exportState: "starting", exportProgress: null });
    // Searching for people keeps its own state.
    expect(starting.runState).toBe("idle");

    const working = run([
      { type: "export-state", payload: { state: "running" } },
      { type: "export-progress", payload: progress },
    ]);
    expect(working).toMatchObject({ activeJob: "export", exportState: "running", exportProgress: progress });
  });

  it("follows pause, resume and stop", () => {
    const states = (["running", "paused", "running", "stopping"] as const).map(
      (state) => run([{ type: "export-state", payload: { state } }]).exportState,
    );
    expect(states).toEqual(["running", "paused", "running", "stopping"]);
    const paused = run([{ type: "export-state", payload: { state: "paused" } }]);
    expect(paused.activeJob).toBe("export");
  });

  it("keeps how it ended after the job frees the slot, whichever event arrives first", () => {
    const events: JobEvent[] = [
      { type: "export-state", payload: { state: "running" } },
      { type: "export-progress", payload: progress },
      { type: "export-finished", payload: finished },
      { type: "export-state", payload: { state: "idle" } },
    ];
    const done = run(events);
    expect(done).toMatchObject({ activeJob: null, exportState: "idle", exportProgress: null, exportResult: finished });

    const swapped = run([...events.slice(0, 2), events[3] as JobEvent, events[2] as JobEvent]);
    expect(swapped).toMatchObject({ activeJob: null, exportState: "idle", exportResult: finished });
  });

  it("ignores a progress event that arrives after the export ended", () => {
    const ended = run([{ type: "export-finished", payload: finished }]);
    expect(run([{ type: "export-progress", payload: progress }], ended)).toBe(ended);
  });

  it("forgets the old result when another export starts or the person dismisses it", () => {
    const ended = run([{ type: "export-finished", payload: finished }]);
    expect(run([{ type: "job-started", job: "export" }], ended).exportResult).toBeNull();
    expect(run([{ type: "dismiss-export-result" }], ended).exportResult).toBeNull();
  });

  it("turns a failed export into an error and frees the slot", () => {
    const state = run([
      { type: "job-started", job: "export" },
      { type: "job-error", payload: { job: "export", error: { code: "files", message: "m" } } },
    ]);
    expect(state).toMatchObject({ activeJob: null, exportState: "idle", exportProgress: null });
    expect(state.error?.job).toBe("export");
  });

  it("does not let an export error touch the search for people", () => {
    const state = run([
      { type: "process-state", payload: { state: "running" } },
      { type: "job-error", payload: { job: "export", error: { code: "files", message: "m" } } },
    ]);
    expect(state.runState).toBe("running");
  });

  it("restores a live export after a WebView reload", () => {
    const state = run([{ type: "hydrate", runState: "idle", job: "export", exportState: "paused" }]);
    expect(state).toMatchObject({ activeJob: "export", exportState: "paused", runState: "idle" });
    const nothing = run([{ type: "hydrate", runState: "idle", job: null, exportState: "idle" }]);
    expect(nothing).toEqual(initialJobState);
  });

  it("keeps processing as the active job when both look alive after a reload", () => {
    const state = run([{ type: "hydrate", runState: "running", job: "process", exportState: "idle" }]);
    expect(state.activeJob).toBe("process");
  });
  it("keeps one entry per unreachable folder and forgets them when a new run starts", () => {
    const usb = { rootId: 2, path: "E:\Camp", label: "Camp" };
    const state = run([
      { type: "job-started", job: "process" },
      { type: "root-unavailable", payload: usb },
      { type: "root-unavailable", payload: usb },
    ]);
    expect(state.unreachable).toEqual([usb]);
    expect(reduceJob(state, { type: "job-started", job: "process" }).unreachable).toEqual([]);
  });

  it("remembers that the safety copy failed, and clears it with the next run", () => {
    const state = run([
      { type: "job-started", job: "process" },
      { type: "backup-warning", payload: { code: "no_space" } },
    ]);
    expect(state.backupWarning).toEqual({ code: "no_space" });
    expect(reduceJob(state, { type: "job-started", job: "process" }).backupWarning).toBeNull();
  });

  it("treats deleting face data like any short job: it only holds the slot", () => {
    const state = reduceJob(initialJobState, { type: "job-started", job: "privacy" });
    expect(state.activeJob).toBe("privacy");
    expect(reduceJob(state, { type: "job-ended", job: "privacy" }).activeJob).toBeNull();
  });
});
