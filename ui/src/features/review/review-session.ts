import type { ReviewItemDto } from "../../api";

/** What the person answered about the face on screen. */
export type Answer = { kind: "confirm"; personId: number } | { kind: "reject" } | { kind: "skip" };

interface Answered {
  item: ReviewItemDto;
  answer: Answer;
}

/**
 * The review as the person lives it: faces still to look at, in order, and the answers given,
 * so the last one can be taken back. Pure state; saving to the backend happens around it.
 */
export interface ReviewSession {
  /** False until the first page of faces arrived. */
  loaded: boolean;
  /** The face on screen is `queue[0]`. */
  queue: ReviewItemDto[];
  /** Faces waiting when the review opened; the "of 63" in "12 of 63". */
  total: number;
  /** Faces answered (not skipped) in this review. */
  answered: number;
  /** Answers in order, the newest last. */
  history: Answered[];
  /** The person said "that is not them" and is picking who it is. */
  choosing: boolean;
}

export const initialSession: ReviewSession = {
  loaded: false,
  queue: [],
  total: 0,
  answered: 0,
  history: [],
  choosing: false,
};

export type SessionAction =
  | { type: "loaded"; items: ReviewItemDto[]; total: number }
  /** The backend's list, to start over from after something did not go as expected. */
  | { type: "reloaded"; items: ReviewItemDto[]; remaining: number }
  | { type: "append"; items: ReviewItemDto[] }
  | { type: "answer"; answer: Answer }
  | { type: "undo" }
  /** Saving an answer failed: the face comes back. */
  | { type: "revert"; faceId: number }
  | { type: "choose-other" }
  | { type: "back" };

export function currentItem(session: ReviewSession): ReviewItemDto | null {
  return session.queue[0] ?? null;
}

/** "12 of 63": the face being looked at and how many there were. */
export function progress(session: ReviewSession): { position: number; total: number } {
  const total = Math.max(session.total, session.answered + session.queue.length);
  return { position: Math.min(session.answered + 1, total), total };
}

/** Faces this review already holds or answered, so a fresh page from the backend can be merged. */
export function knownFaceIds(session: ReviewSession): Set<number> {
  const known = new Set(session.queue.map((i) => i.faceId));
  for (const { item, answer } of session.history) if (answer.kind !== "skip") known.add(item.faceId);
  return known;
}

export function showsAllDone(session: ReviewSession): boolean {
  return session.loaded && session.queue.length === 0;
}

function lastIndexOf(history: Answered[], faceId: number): number {
  for (let i = history.length - 1; i >= 0; i--) if (history[i]?.item.faceId === faceId) return i;
  return -1;
}

export function reduceSession(state: ReviewSession, action: SessionAction): ReviewSession {
  switch (action.type) {
    case "loaded":
      return { ...initialSession, loaded: true, queue: action.items, total: action.total };
    case "reloaded":
      return {
        ...state,
        loaded: true,
        queue: action.items,
        total: Math.max(state.total, state.answered + action.remaining),
        history: [],
        choosing: false,
      };
    case "append": {
      const known = knownFaceIds(state);
      const fresh = action.items.filter((i) => !known.has(i.faceId));
      return fresh.length === 0 ? state : { ...state, queue: [...state.queue, ...fresh] };
    }
    case "answer": {
      const [item, ...rest] = state.queue;
      if (!item) return state;
      const history = [...state.history, { item, answer: action.answer }];
      if (action.answer.kind === "skip") {
        return { ...state, queue: [...rest, item], history, choosing: false };
      }
      return { ...state, queue: rest, answered: state.answered + 1, history, choosing: false };
    }
    case "undo": {
      const last = state.history.at(-1);
      if (!last) return state;
      const history = state.history.slice(0, -1);
      if (last.answer.kind === "skip") {
        const queue = [last.item, ...state.queue.filter((i) => i.faceId !== last.item.faceId)];
        return { ...state, queue, history, choosing: false };
      }
      return { ...state, queue: [last.item, ...state.queue], answered: state.answered - 1, history, choosing: false };
    }
    case "revert": {
      const index = lastIndexOf(state.history, action.faceId);
      const entry = state.history[index];
      if (!entry) return state;
      const history = state.history.filter((_, i) => i !== index);
      if (entry.answer.kind === "skip") {
        const queue = [entry.item, ...state.queue.filter((i) => i.faceId !== entry.item.faceId)];
        return { ...state, queue, history, choosing: false };
      }
      return { ...state, queue: [entry.item, ...state.queue], answered: state.answered - 1, history, choosing: false };
    }
    case "choose-other":
      return state.queue.length > 0 ? { ...state, choosing: true } : state;
    case "back":
      return { ...state, choosing: false };
  }
}
