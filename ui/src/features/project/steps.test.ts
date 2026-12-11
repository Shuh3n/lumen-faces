import { describe, expect, it } from "vitest";

import type { ProjectSummary } from "../../api";
import { deriveSteps, isStepLocked, type ShareInput, stepIsWorking } from "./steps";

type Input = Pick<ProjectSummary, "peopleCount" | "counts" | "decisions">;

const none = { pending: 0, processing: 0, done: 0, failed: 0, missing: 0, unsupported: 0, total: 0 };
const noDecisions = { auto: 0, review: 0, unknown: 0, manual: 0, rejected: 0 };

function summary(overrides: Partial<Input> = {}): Input {
  return { peopleCount: 0, counts: none, decisions: noDecisions, ...overrides };
}
const idle = { activeJob: null, runState: "idle" } as const;

describe("deriveSteps", () => {
  it("starts with people as the step to do", () => {
    expect(deriveSteps(summary(), idle)).toEqual({
      people: "todo",
      photos: "todo",
      results: "todo",
      share: "todo",
      current: "people",
      resultsToCheck: false,
      shareUnfinished: false,
    });
  });

  it("marks people done once someone is enrolled and moves on to photos", () => {
    const steps = deriveSteps(summary({ peopleCount: 3 }), idle);
    expect(steps.people).toBe("done");
    expect(steps.current).toBe("photos");
  });

  it("keeps photos to do while scanned photos are all waiting", () => {
    const steps = deriveSteps(
      summary({ peopleCount: 3, counts: { ...none, pending: 100, total: 100 } }),
      idle,
    );
    expect(steps.photos).toBe("todo");
  });

  it("shows photos in progress while a scan or a run is active", () => {
    const base = summary({ peopleCount: 3, counts: { ...none, pending: 100, total: 100 } });
    expect(deriveSteps(base, { activeJob: "scan", runState: "idle" }).photos).toBe("inProgress");
    expect(deriveSteps(base, { activeJob: "process", runState: "running" }).photos).toBe("inProgress");
    expect(deriveSteps(base, { activeJob: null, runState: "paused" }).photos).toBe("inProgress");
  });

  it("shows photos in progress when a stopped run left some work for later", () => {
    const steps = deriveSteps(
      summary({ peopleCount: 3, counts: { ...none, pending: 40, done: 60, total: 100 } }),
      idle,
    );
    expect(steps.photos).toBe("inProgress");
    expect(steps.current).toBe("photos");
  });

  it("marks photos done when nothing is waiting, even if some photos had problems", () => {
    const steps = deriveSteps(
      summary({
        peopleCount: 3,
        counts: { ...none, done: 97, failed: 2, unsupported: 1, total: 100 },
      }),
      idle,
    );
    expect(steps.photos).toBe("done");
    expect(steps.current).toBe("results");
  });

  it("marks results done only when matching decided faces and none are left to check", () => {
    const steps = deriveSteps(
      summary({
        peopleCount: 3,
        counts: { ...none, done: 10, total: 10 },
        decisions: { ...noDecisions, auto: 20, review: 0, unknown: 4 },
      }),
      idle,
    );
    expect(steps).toMatchObject({
      people: "done",
      photos: "done",
      results: "done",
      // Everything is checked, so the next thing to do is share.
      current: "share",
      resultsToCheck: false,
    });
  });

  it("keeps results in progress, flagged to check, while faces still need a look", () => {
    const steps = deriveSteps(
      summary({
        peopleCount: 3,
        counts: { ...none, done: 10, total: 10 },
        decisions: { ...noDecisions, auto: 20, review: 3, unknown: 4 },
      }),
      idle,
    );
    expect(steps).toMatchObject({ results: "inProgress", resultsToCheck: true, current: "results" });
  });

  it("does not call results done when nothing was decided, even with no faces to check", () => {
    const steps = deriveSteps(summary({ peopleCount: 3, counts: { ...none, done: 10, total: 10 } }), idle);
    expect(steps.results).toBe("todo");
    expect(steps.resultsToCheck).toBe(false);
  });

  it("points at the step whose job is running, whatever else is missing", () => {
    expect(deriveSteps(summary(), { activeJob: "enroll", runState: "idle" })).toMatchObject({
      people: "inProgress",
      current: "people",
    });
    expect(deriveSteps(summary(), { activeJob: "match", runState: "idle" })).toMatchObject({
      results: "inProgress",
      current: "results",
    });
    expect(deriveSteps(summary(), { activeJob: "scan", runState: "idle" }).current).toBe("photos");
  });
});

describe("deriveSteps: share", () => {
  const ready = summary({
    peopleCount: 3,
    counts: { ...none, done: 10, total: 10 },
    decisions: { ...noDecisions, auto: 20, review: 0, unknown: 4 },
  });
  const exported: ShareInput = { hasExport: true, unfinished: false };

  it("becomes the step to do once every face is checked", () => {
    expect(deriveSteps(ready, idle)).toMatchObject({ results: "done", share: "todo", current: "share" });
  });

  it("stays after results while faces are still to check", () => {
    const toCheck = summary({ ...ready, decisions: { ...noDecisions, auto: 20, review: 2 } });
    expect(deriveSteps(toCheck, idle)).toMatchObject({ results: "inProgress", share: "todo", current: "results" });
  });

  it("is done after an export that finished, and stays the last card", () => {
    expect(deriveSteps(ready, idle, exported)).toMatchObject({ share: "done", current: "share", shareUnfinished: false });
  });

  it("is still done when an export was made while some faces were left to check", () => {
    const toCheck = summary({ ...ready, decisions: { ...noDecisions, auto: 20, review: 2 } });
    expect(deriveSteps(toCheck, idle, exported).share).toBe("done");
  });

  it("is open, and flagged, while an export waits to be continued", () => {
    const steps = deriveSteps(ready, idle, { hasExport: true, unfinished: true });
    expect(steps).toMatchObject({ share: "inProgress", shareUnfinished: true, current: "share" });
  });

  it("is in progress, and the current step, while an export runs or is paused", () => {
    for (const exportState of ["starting", "running", "paused", "stopping"] as const) {
      expect(deriveSteps(ready, { activeJob: "export", runState: "idle", exportState })).toMatchObject({
        share: "inProgress",
        current: "share",
        shareUnfinished: false,
      });
    }
  });

  it("does not hide the search for people when both look alive", () => {
    const steps = deriveSteps(ready, { activeJob: "process", runState: "running", exportState: "idle" });
    expect(steps.current).toBe("photos");
  });
});

describe("stepIsWorking", () => {
  it("is true only while the step's own job really runs", () => {
    expect(stepIsWorking("people", { activeJob: "enroll", runState: "idle" })).toBe(true);
    expect(stepIsWorking("photos", { activeJob: "scan", runState: "idle" })).toBe(true);
    expect(stepIsWorking("photos", { activeJob: "process", runState: "running" })).toBe(true);
    expect(stepIsWorking("results", { activeJob: "match", runState: "idle" })).toBe(true);
  });

  it("is true for sharing only while the export really runs", () => {
    expect(stepIsWorking("share", { activeJob: "export", runState: "idle", exportState: "running" })).toBe(true);
    expect(stepIsWorking("share", { activeJob: "export", runState: "idle", exportState: "paused" })).toBe(false);
    expect(stepIsWorking("share", { activeJob: null, runState: "idle", exportState: "idle" })).toBe(false);
  });

  it("is false when idle or paused", () => {
    expect(stepIsWorking("photos", { activeJob: null, runState: "idle" })).toBe(false);
    expect(stepIsWorking("photos", { activeJob: "process", runState: "paused" })).toBe(false);
    expect(stepIsWorking("people", { activeJob: "scan", runState: "idle" })).toBe(false);
  });
});

describe("isStepLocked", () => {
  it("opens steps one at a time as there is something to build on", () => {
    const fresh = summary();
    expect(["people", "photos", "results", "share"].map((id) => isStepLocked(id as never, fresh))).toEqual([
      false,
      true,
      true,
      true,
    ]);
    const withPeople = summary({ peopleCount: 1 });
    expect(isStepLocked("photos", withPeople)).toBe(false);
    expect(isStepLocked("results", withPeople)).toBe(true);
    const checked = summary({ peopleCount: 1, counts: { ...none, done: 5, total: 5 } });
    expect(isStepLocked("results", checked)).toBe(false);
    expect(isStepLocked("share", checked)).toBe(true);
    const sorted = summary({ peopleCount: 1, counts: { ...none, done: 5, total: 5 }, decisions: { ...noDecisions, auto: 3 } });
    expect(isStepLocked("share", sorted)).toBe(false);
  });

  it("never locks out a project that already has later data", () => {
    expect(isStepLocked("photos", summary({ counts: { ...none, done: 2, total: 2 } }))).toBe(false);
    expect(isStepLocked("share", summary(), true)).toBe(false);
  });
});
