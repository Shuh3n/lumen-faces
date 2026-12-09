import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useReducer, useRef, useState } from "react";

import { api, type FaceDecision, thumbUrl } from "../../api";
import { toUserError, type UserError } from "../../lib/errors";
import { queryKeys, refreshSummary } from "../../state/queries";
import type { ReviewCommand } from "./keymap";
import {
  type Answer,
  currentItem,
  initialSession,
  knownFaceIds,
  progress,
  reduceSession,
  showsAllDone,
} from "./review-session";
import { ReviewView } from "./ReviewView";

/** Faces fetched at a time. */
const PAGE_SIZE = 50;
/** More faces are fetched when this few are left, so the next one is always ready. */
const REFILL_AT = 8;
/** Faces whose pictures are loaded ahead of time. */
const PRELOAD_AHEAD = 3;
const SCOPE = { id: "review-decisions" } as const;

function toWire(answer: Answer): FaceDecision {
  return answer.kind === "confirm" ? { kind: "confirm", personId: answer.personId } : { kind: answer.kind };
}

interface ReviewScreenProps {
  onLeave: () => void;
  onSeePeople: () => void;
}

/**
 * The review flow. Every answer shows its effect at once (the next face appears) and is saved
 * in the background, one at a time and in order; if saving fails the face comes back.
 */
export function ReviewScreen({ onLeave, onSeePeople }: ReviewScreenProps) {
  const client = useQueryClient();
  const [session, dispatch] = useReducer(reduceSession, initialSession);
  const [error, setError] = useState<UserError | null>(null);
  const [saveFailed, setSaveFailed] = useState(false);
  const [justUndone, setJustUndone] = useState(false);
  const [exhausted, setExhausted] = useState(false);
  const latest = useRef(session);
  latest.current = session;
  const refilling = useRef(false);

  const fetchPage = useCallback(
    () =>
      client.fetchQuery({
        queryKey: [...queryKeys.review, "queue"],
        queryFn: () => api.reviewQueue(false, 0, PAGE_SIZE),
        staleTime: 0,
        gcTime: 0,
      }),
    [client],
  );

  const load = useCallback(async () => {
    setError(null);
    setExhausted(false);
    try {
      const page = await fetchPage();
      dispatch({ type: "loaded", items: page.items, total: page.total });
    } catch (failure) {
      setError(toUserError(failure));
    }
  }, [fetchPage]);

  /** Starts over from what the backend holds, after something did not go as expected. */
  const reload = useCallback(async () => {
    try {
      const page = await fetchPage();
      dispatch({ type: "reloaded", items: page.items, remaining: page.total });
    } catch (failure) {
      setError(toUserError(failure));
    }
  }, [fetchPage]);

  /** Fetches more faces; resolves with how many were new. */
  const refill = useCallback(async (): Promise<number> => {
    if (refilling.current) return 0;
    refilling.current = true;
    try {
      const page = await fetchPage();
      const known = knownFaceIds(latest.current);
      const fresh = page.items.filter((i) => !known.has(i.faceId));
      if (fresh.length > 0) dispatch({ type: "append", items: fresh });
      return fresh.length;
    } catch {
      return 0;
    } finally {
      refilling.current = false;
    }
  }, [fetchPage]);

  useEffect(() => {
    void load();
  }, [load]);

  const decide = useMutation({
    scope: SCOPE,
    mutationFn: (vars: { faceId: number; decision: FaceDecision }) => api.decideFace(vars.faceId, vars.decision),
    onError: (_failure, vars) => {
      dispatch({ type: "revert", faceId: vars.faceId });
      setSaveFailed(true);
    },
    onSettled: () => void refreshSummary(client),
  });

  const undo = useMutation({
    scope: SCOPE,
    mutationFn: (_vars: { faceId: number }) => api.undoDecisions(1),
    onSuccess: (result, vars) => {
      // The backend took back another face than expected: trust it, and start over from it.
      if (result.faces[0] !== vars.faceId) void reload();
    },
    onError: () => {
      setSaveFailed(true);
      void reload();
    },
    onSettled: () => void refreshSummary(client),
  });

  const answer = useCallback(
    (faceId: number, given: Answer) => {
      setSaveFailed(false);
      setJustUndone(false);
      dispatch({ type: "answer", answer: given });
      decide.mutate({ faceId, decision: toWire(given) });
      if (latest.current.queue.length - 1 <= REFILL_AT) void refill();
    },
    [decide, refill],
  );

  const leave = useCallback(() => {
    void client.invalidateQueries({ queryKey: queryKeys.people });
    void client.invalidateQueries({ queryKey: ["gallery"] });
    void client.invalidateQueries({ queryKey: queryKeys.calibration });
    void refreshSummary(client);
    onLeave();
  }, [client, onLeave]);

  const seePeople = useCallback(() => {
    void client.invalidateQueries({ queryKey: queryKeys.people });
    void client.invalidateQueries({ queryKey: ["gallery"] });
    void client.invalidateQueries({ queryKey: queryKeys.calibration });
    void refreshSummary(client);
    onSeePeople();
  }, [client, onSeePeople]);

  const onCommand = useCallback(
    (command: ReviewCommand) => {
      const state = latest.current;
      const item = currentItem(state);
      switch (command.type) {
        case "yes": {
          const top = item?.candidates[0];
          if (item && top) answer(item.faceId, { kind: "confirm", personId: top.personId });
          break;
        }
        case "pick": {
          const chosen = item?.candidates[command.index + 1];
          if (item && chosen) answer(item.faceId, { kind: "confirm", personId: chosen.personId });
          break;
        }
        case "not-them":
          if (!item) break;
          // With nobody else suggested there is nothing to choose: it is "not on the list".
          if (item.candidates.length > 1) dispatch({ type: "choose-other" });
          else answer(item.faceId, { kind: "reject" });
          break;
        case "nobody":
          if (item) answer(item.faceId, { kind: "reject" });
          break;
        case "skip":
          if (item) answer(item.faceId, { kind: "skip" });
          break;
        case "undo": {
          const last = state.history.at(-1);
          if (!last) break;
          setSaveFailed(false);
          setJustUndone(true);
          dispatch({ type: "undo" });
          undo.mutate({ faceId: last.item.faceId });
          break;
        }
        case "back":
          dispatch({ type: "back" });
          break;
        case "leave":
          leave();
          break;
      }
    },
    [answer, leave, undo],
  );

  // The queue ran dry: look once more for faces this page did not hold before saying "all done".
  const loaded = session.loaded;
  const empty = session.queue.length === 0;
  const finished = showsAllDone(session) && (exhausted || session.answered >= session.total);
  useEffect(() => {
    if (!loaded) return;
    if (!empty) {
      setExhausted(false);
      return;
    }
    if (finished) return;
    let cancelled = false;
    void refill().then((added) => {
      if (!cancelled && added === 0) setExhausted(true);
    });
    return () => {
      cancelled = true;
    };
  }, [loaded, empty, finished, refill]);

  // The next faces' pictures are fetched before they are needed, so each answer shows the next
  // face at once. The window keeps them (they are served as immutable).
  const preloaded = useRef(new Set<string>());
  const upcoming = session.queue.slice(0, PRELOAD_AHEAD + 1);
  const upcomingKey = upcoming.map((i) => i.faceId).join(",");
  useEffect(() => {
    for (const next of upcoming) {
      const urls = [
        thumbUrl("face", next.faceId),
        thumbUrl("photo", next.photoId),
        ...next.candidates.flatMap((c) => (c.referenceFaceId == null ? [] : [thumbUrl("face", c.referenceFaceId)])),
      ];
      for (const url of urls) {
        if (preloaded.current.has(url)) continue;
        preloaded.current.add(url);
        new Image().src = url;
      }
    }
    // `upcomingKey` stands for the list.
  }, [upcomingKey]);

  const item = currentItem(session);
  const { position, total } = progress(session);
  const status = finished ? "done" : loaded && item ? "asking" : "loading";

  return (
    <ReviewView
      status={status}
      item={item}
      position={position}
      total={total}
      answered={session.answered}
      choosing={session.choosing}
      canUndo={session.history.length > 0}
      justUndone={justUndone}
      saveFailed={saveFailed}
      error={error}
      onCommand={onCommand}
      onRetry={() => void load()}
      onLeave={leave}
      onSeePeople={seePeople}
    />
  );
}
