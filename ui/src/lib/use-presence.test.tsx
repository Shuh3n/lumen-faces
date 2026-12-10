import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ENTER_MS, EXIT_MS, motionEnabled } from "./motion";
import { usePresenceItems } from "./use-presence";

function stubMotion(reduce: boolean | "unsupported") {
  if (reduce === "unsupported") {
    vi.stubGlobal("matchMedia", undefined);
    return;
  }
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: reduce && query.includes("reduce"),
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
}

const keyOf = (item: { id: string }) => item.id;
const a = { id: "a" };
const b = { id: "b" };
const c = { id: "c" };

function phases(entries: { key: string; phase: string }[]) {
  return entries.map((e) => `${e.key}:${e.phase}`);
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe("motionEnabled", () => {
  it("is off where matchMedia does not exist (jsdom, old webviews)", () => {
    stubMotion("unsupported");
    expect(motionEnabled()).toBe(false);
  });

  it("is off when the person asks for reduced motion", () => {
    stubMotion(true);
    expect(motionEnabled()).toBe(false);
  });

  it("is on otherwise", () => {
    stubMotion(false);
    expect(motionEnabled()).toBe(true);
  });
});

describe("usePresenceItems without motion", () => {
  beforeEach(() => stubMotion(true));

  it("adds and removes instantly, with nothing left to wait for", () => {
    const { result, rerender } = renderHook(({ items }) => usePresenceItems(items, keyOf), {
      initialProps: { items: [a, b] },
    });
    expect(phases(result.current)).toEqual(["a:idle", "b:idle"]);
    rerender({ items: [a, b, c] });
    expect(phases(result.current)).toEqual(["a:idle", "b:idle", "c:idle"]);
    rerender({ items: [a, c] });
    expect(phases(result.current)).toEqual(["a:idle", "c:idle"]);
  });
});

describe("usePresenceItems with motion", () => {
  beforeEach(() => {
    stubMotion(false);
    vi.useFakeTimers();
  });

  it("shows the first items without an entrance", () => {
    const { result } = renderHook(() => usePresenceItems([a, b], keyOf));
    expect(phases(result.current)).toEqual(["a:idle", "b:idle"]);
  });

  it("marks a new item as entering, then settles it", () => {
    const { result, rerender } = renderHook(({ items }) => usePresenceItems(items, keyOf), {
      initialProps: { items: [a] },
    });
    rerender({ items: [a, b] });
    expect(phases(result.current)).toEqual(["a:idle", "b:enter"]);
    act(() => void vi.advanceTimersByTime(ENTER_MS));
    expect(phases(result.current)).toEqual(["a:idle", "b:idle"]);
  });

  it("keeps a removed item in place, exiting, until the exit time has passed", () => {
    const { result, rerender } = renderHook(({ items }) => usePresenceItems(items, keyOf), {
      initialProps: { items: [a, b, c] },
    });
    rerender({ items: [a, c] });
    expect(phases(result.current)).toEqual(["a:idle", "b:exit", "c:idle"]);
    act(() => void vi.advanceTimersByTime(EXIT_MS - 1));
    expect(phases(result.current)).toEqual(["a:idle", "b:exit", "c:idle"]);
    act(() => void vi.advanceTimersByTime(1));
    expect(phases(result.current)).toEqual(["a:idle", "c:idle"]);
  });

  it("brings back an item that returns while it is leaving", () => {
    const { result, rerender } = renderHook(({ items }) => usePresenceItems(items, keyOf), {
      initialProps: { items: [a, b] },
    });
    rerender({ items: [a] });
    expect(phases(result.current)).toEqual(["a:idle", "b:exit"]);
    rerender({ items: [a, b] });
    expect(phases(result.current)).toEqual(["a:idle", "b:enter"]);
    act(() => void vi.advanceTimersByTime(EXIT_MS + ENTER_MS));
    expect(phases(result.current)).toEqual(["a:idle", "b:idle"]);
  });

  it("keeps the last data of a leaving item, not the data it would have now", () => {
    const { result, rerender } = renderHook(({ items }) => usePresenceItems(items, keyOf), {
      initialProps: { items: [{ id: "a", label: "old" }] },
    });
    rerender({ items: [] as { id: string; label: string }[] });
    expect(result.current[0]?.item.label).toBe("old");
  });

  it("clears its timers when unmounted", () => {
    const { rerender, unmount } = renderHook(({ items }) => usePresenceItems(items, keyOf), {
      initialProps: { items: [a] },
    });
    rerender({ items: [] });
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
