import { describe, expect, it } from "vitest";

import type { ReviewItemDto } from "../../api";
import {
  currentItem,
  initialSession,
  progress,
  type ReviewSession,
  reduceSession,
  showsAllDone,
} from "./review-session";

const item = (faceId: number): ReviewItemDto => ({
  faceId,
  photoId: faceId + 100,
  unknown: false,
  lowQuality: false,
  candidates: [{ personId: 1, name: "Ana Pérez", referenceFaceId: 9 }],
});

const loaded = (ids: number[], total = ids.length): ReviewSession =>
  reduceSession(initialSession, { type: "loaded", items: ids.map(item), total });

const ids = (session: ReviewSession) => session.queue.map((i) => i.faceId);

describe("review session", () => {
  it("starts empty and loading", () => {
    expect(currentItem(initialSession)).toBeNull();
    expect(initialSession.loaded).toBe(false);
  });

  it("shows the first face of the queue", () => {
    const session = loaded([1, 2, 3], 63);
    expect(currentItem(session)?.faceId).toBe(1);
    expect(progress(session)).toEqual({ position: 1, total: 63 });
  });

  it("moves to the next face after a confirmation and counts it", () => {
    const session = reduceSession(loaded([1, 2, 3], 3), { type: "answer", answer: { kind: "confirm", personId: 1 } });
    expect(ids(session)).toEqual([2, 3]);
    expect(session.answered).toBe(1);
    expect(progress(session)).toEqual({ position: 2, total: 3 });
  });

  it("treats 'not on the list' like an answer", () => {
    const session = reduceSession(loaded([1, 2]), { type: "answer", answer: { kind: "reject" } });
    expect(ids(session)).toEqual([2]);
    expect(session.answered).toBe(1);
  });

  it("sends a skipped face to the end without counting it as answered", () => {
    const session = reduceSession(loaded([1, 2, 3], 3), { type: "answer", answer: { kind: "skip" } });
    expect(ids(session)).toEqual([2, 3, 1]);
    expect(session.answered).toBe(0);
    expect(progress(session)).toEqual({ position: 1, total: 3 });
  });

  it("undoes an answer by bringing the same face back, first", () => {
    let session = loaded([1, 2, 3], 3);
    session = reduceSession(session, { type: "answer", answer: { kind: "confirm", personId: 1 } });
    session = reduceSession(session, { type: "answer", answer: { kind: "reject" } });
    session = reduceSession(session, { type: "undo" });
    expect(ids(session)).toEqual([2, 3]);
    expect(session.answered).toBe(1);
    session = reduceSession(session, { type: "undo" });
    expect(ids(session)).toEqual([1, 2, 3]);
    expect(session.answered).toBe(0);
    expect(session.history).toEqual([]);
  });

  it("undoes a skip by putting the face back at the front", () => {
    let session = loaded([1, 2, 3], 3);
    session = reduceSession(session, { type: "answer", answer: { kind: "skip" } });
    session = reduceSession(session, { type: "undo" });
    expect(ids(session)).toEqual([1, 2, 3]);
  });

  it("has nothing to undo at the start", () => {
    const session = loaded([1, 2]);
    expect(reduceSession(session, { type: "undo" })).toBe(session);
  });

  it("adds new faces at the end and ignores the ones it already knows", () => {
    let session = loaded([1, 2, 3], 5);
    session = reduceSession(session, { type: "answer", answer: { kind: "confirm", personId: 1 } });
    // The server may still list the face that was just answered while the save is in flight.
    session = reduceSession(session, { type: "append", items: [1, 2, 3, 4, 5].map(item) });
    expect(ids(session)).toEqual([2, 3, 4, 5]);
  });

  it("puts a face back when saving its answer failed", () => {
    let session = loaded([1, 2, 3], 3);
    session = reduceSession(session, { type: "answer", answer: { kind: "confirm", personId: 1 } });
    session = reduceSession(session, { type: "answer", answer: { kind: "confirm", personId: 1 } });
    session = reduceSession(session, { type: "revert", faceId: 1 });
    expect(ids(session)).toEqual([1, 3]);
    expect(session.answered).toBe(1);
    expect(session.history.map((h) => h.item.faceId)).toEqual([2]);
  });

  it("offers alternatives only until an answer or going back", () => {
    let session = loaded([1, 2]);
    session = reduceSession(session, { type: "choose-other" });
    expect(session.choosing).toBe(true);
    expect(reduceSession(session, { type: "back" }).choosing).toBe(false);
    expect(reduceSession(session, { type: "answer", answer: { kind: "reject" } }).choosing).toBe(false);
    const afterAnswer = reduceSession(loaded([1, 2, 3]), { type: "answer", answer: { kind: "reject" } });
    const choosingAgain = reduceSession(afterAnswer, { type: "choose-other" });
    expect(reduceSession(choosingAgain, { type: "undo" }).choosing).toBe(false);
  });

  it("only offers alternatives when there is a face to ask about", () => {
    expect(reduceSession(initialSession, { type: "choose-other" }).choosing).toBe(false);
  });

  it("knows when everything was reviewed", () => {
    let session = loaded([1], 1);
    expect(showsAllDone(session)).toBe(false);
    session = reduceSession(session, { type: "answer", answer: { kind: "confirm", personId: 1 } });
    expect(showsAllDone(session)).toBe(true);
    expect(showsAllDone(initialSession)).toBe(false);
  });

  it("starts over from the server's list, keeping what was answered", () => {
    let session = loaded([1, 2, 3], 3);
    session = reduceSession(session, { type: "answer", answer: { kind: "confirm", personId: 1 } });
    session = reduceSession(session, { type: "reloaded", items: [2, 3].map(item), remaining: 2 });
    expect(ids(session)).toEqual([2, 3]);
    expect(session.answered).toBe(1);
    expect(session.total).toBe(3);
    expect(session.history).toEqual([]);
  });
});
