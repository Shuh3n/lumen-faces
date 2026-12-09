import type { TFunction } from "i18next";

export type EtaBucket =
  | { kind: "unknown" }
  | { kind: "lessThanMinute" }
  | { kind: "minutes"; count: number }
  | { kind: "hours"; count: number };

/** Turns raw seconds into the coarse, honest buckets people can read at a glance. */
export function etaBucket(seconds: number | null | undefined): EtaBucket {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return { kind: "unknown" };
  if (seconds < 45) return { kind: "lessThanMinute" };
  const minutes = Math.round(seconds / 60);
  if (minutes < 90) return { kind: "minutes", count: Math.max(1, minutes) };
  return { kind: "hours", count: Math.round(seconds / 3600) };
}

/** "About 4 minutes left", "Less than a minute left", ... in the active language. */
export function formatEta(t: TFunction, seconds: number | null | undefined): string {
  const bucket = etaBucket(seconds);
  switch (bucket.kind) {
    case "unknown":
      return t("eta.calculating");
    case "lessThanMinute":
      return t("eta.lessThanMinute");
    case "minutes":
      return t("eta.minutes", { count: bucket.count });
    case "hours":
      return t("eta.hours", { count: bucket.count });
  }
}

/** Whole percent, rounded down so "100%" is only shown when everything is done. */
export function percentOf(done: number, total: number): number {
  if (total <= 0) return 0;
  return Math.min(100, Math.floor((done / total) * 100));
}

/** The percent a screen reader hears: only every 10% (0, 10, ... 100), never every tick. */
export function announcedPercent(percent: number | null): number | null {
  if (percent === null) return null;
  return Math.min(100, Math.floor(percent / 10) * 10);
}
