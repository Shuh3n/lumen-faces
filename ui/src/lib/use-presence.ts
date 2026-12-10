import { useEffect, useRef, useState } from "react";

import { ENTER_MS, EXIT_MS, motionEnabled } from "./motion";

export type PresencePhase = "idle" | "enter" | "exit";

export interface PresenceEntry<T> {
  key: string;
  item: T;
  phase: PresencePhase;
}

function reconcile<T>(
  previous: readonly PresenceEntry<T>[],
  items: readonly T[],
  keyOf: (item: T) => string | number,
  animate: boolean,
): PresenceEntry<T>[] {
  const before = new Map(previous.map((entry) => [entry.key, entry]));
  const current: PresenceEntry<T>[] = items.map((item) => {
    const key = String(keyOf(item));
    const known = before.get(key);
    let phase: PresencePhase;
    if (!known) phase = animate ? "enter" : "idle";
    else if (known.phase === "exit") phase = animate ? "enter" : "idle";
    else phase = animate ? known.phase : "idle";
    return { key, item, phase };
  });
  const present = new Set(current.map((entry) => entry.key));
  if (animate) {
    // Items that left stay where they were, marked as exiting, until their timer removes them.
    previous.forEach((entry, index) => {
      if (present.has(entry.key)) return;
      current.splice(Math.min(index, current.length), 0, { ...entry, phase: "exit" });
    });
  }
  return current;
}

function same<T>(a: readonly PresenceEntry<T>[], b: readonly PresenceEntry<T>[]): boolean {
  return a.length === b.length && a.every((e, i) => e.key === b[i]?.key && e.item === b[i]?.item && e.phase === b[i]?.phase);
}

/**
 * Keeps removed items mounted, marked `exit`, long enough for their exit animation, and marks new
 * items `enter` (the very first items are `idle`: a screen is not animated just for being opened).
 * Timers instead of `animationend`: the event never fires in jsdom nor when motion is reduced, and a
 * missed event would leave a ghost item on screen. With reduced motion everything is instant.
 */
export function usePresenceItems<T>(items: readonly T[], keyOf: (item: T) => string | number): PresenceEntry<T>[] {
  const [entries, setEntries] = useState<PresenceEntry<T>[]>(() =>
    items.map((item) => ({ key: String(keyOf(item)), item, phase: "idle" as const })),
  );
  const next = reconcile(entries, items, keyOf, motionEnabled());
  if (!same(next, entries)) setEntries(next);

  const timers = useRef(new Map<string, { phase: PresencePhase; id: ReturnType<typeof setTimeout> }>());
  useEffect(() => {
    const live = timers.current;
    const keys = new Set(entries.map((entry) => entry.key));
    for (const [key, timer] of live) {
      const entry = entries.find((e) => e.key === key);
      if (!keys.has(key) || entry?.phase !== timer.phase) {
        clearTimeout(timer.id);
        live.delete(key);
      }
    }
    for (const { key, phase } of entries) {
      if (phase === "idle" || live.has(key)) continue;
      const id = setTimeout(
        () => {
          live.delete(key);
          setEntries((now) =>
            phase === "exit"
              ? now.filter((e) => !(e.key === key && e.phase === "exit"))
              : now.map((e) => (e.key === key && e.phase === "enter" ? { ...e, phase: "idle" as const } : e)),
          );
        },
        phase === "exit" ? EXIT_MS : ENTER_MS,
      );
      live.set(key, { phase, id });
    }
  }, [entries]);
  useEffect(() => {
    const live = timers.current;
    return () => {
      for (const { id } of live.values()) clearTimeout(id);
      live.clear();
    };
  }, []);

  return next;
}
