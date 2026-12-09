import { describe, expect, it } from "vitest";

import i18n from "../i18n";
import { announcedPercent, etaBucket, formatEta, percentOf } from "./format";

describe("etaBucket", () => {
  it("has no estimate without data", () => {
    expect(etaBucket(null)).toEqual({ kind: "unknown" });
    expect(etaBucket(undefined)).toEqual({ kind: "unknown" });
    expect(etaBucket(Number.NaN)).toEqual({ kind: "unknown" });
  });

  it("says less than a minute up to 45 seconds", () => {
    expect(etaBucket(0)).toEqual({ kind: "lessThanMinute" });
    expect(etaBucket(44)).toEqual({ kind: "lessThanMinute" });
  });

  it("rounds to whole minutes", () => {
    expect(etaBucket(45)).toEqual({ kind: "minutes", count: 1 });
    expect(etaBucket(240)).toEqual({ kind: "minutes", count: 4 });
    expect(etaBucket(269)).toEqual({ kind: "minutes", count: 4 });
    expect(etaBucket(271)).toEqual({ kind: "minutes", count: 5 });
  });

  it("switches to hours from 90 minutes", () => {
    expect(etaBucket(89 * 60)).toEqual({ kind: "minutes", count: 89 });
    expect(etaBucket(90 * 60)).toEqual({ kind: "hours", count: 2 });
    expect(etaBucket(3 * 3600)).toEqual({ kind: "hours", count: 3 });
  });
});

describe("formatEta", () => {
  it("formats English with plural rules", () => {
    const t = i18n.getFixedT("en");
    expect(formatEta(t, 240)).toBe("About 4 minutes left");
    expect(formatEta(t, 60)).toBe("About 1 minute left");
    expect(formatEta(t, 10)).toBe("Less than a minute left");
    expect(formatEta(t, 2 * 3600)).toBe("About 2 hours left");
    expect(formatEta(t, null)).toBe("Calculating the time left…");
  });

  it("formats Spanish with plural rules", () => {
    const t = i18n.getFixedT("es");
    expect(formatEta(t, 240)).toBe("Faltan unos 4 minutos");
    expect(formatEta(t, 60)).toBe("Falta aproximadamente 1 minuto");
    expect(formatEta(t, 10)).toBe("Falta menos de un minuto");
    expect(formatEta(t, 3 * 3600)).toBe("Faltan unas 3 horas");
  });

  it("formats progress counts per language", () => {
    expect(i18n.getFixedT("en")("photos.progress", { done: 1230, count: 3000 })).toBe(
      "1,230 of 3,000 photos",
    );
    expect(i18n.getFixedT("en")("photos.progress", { done: 0, count: 1 })).toBe("0 of 1 photo");
    expect(i18n.getFixedT("es")("photos.progress", { done: 1230, count: 3000 })).toBe(
      "1230 de 3000 fotos",
    );
  });
});

describe("percentOf", () => {
  it("clamps and rounds down so 100% only shows when truly done", () => {
    expect(percentOf(0, 0)).toBe(0);
    expect(percentOf(1, 3)).toBe(33);
    expect(percentOf(2999, 3000)).toBe(99);
    expect(percentOf(3000, 3000)).toBe(100);
    expect(percentOf(5, 3)).toBe(100);
  });
});

describe("announcedPercent", () => {
  it("rounds down to a multiple of 10 so screen readers hear 11 updates, not 100", () => {
    expect(announcedPercent(null)).toBeNull();
    expect(announcedPercent(0)).toBe(0);
    expect(announcedPercent(9)).toBe(0);
    expect(announcedPercent(10)).toBe(10);
    expect(announcedPercent(41)).toBe(40);
    expect(announcedPercent(99)).toBe(90);
    expect(announcedPercent(100)).toBe(100);
  });
});
