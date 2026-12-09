import { describe, expect, it } from "vitest";

import type { CalibrationDto } from "../../api";
import { cardState, describeChange } from "./card-state";

const base: CalibrationDto = {
  labels: 0,
  moreNeeded: 20,
  current: { high: 0.45, low: 0.3 },
  suggested: null,
  customized: false,
};

describe("describeChange", () => {
  it("says stricter when Lumen would ask for more resemblance", () => {
    expect(describeChange({ high: 0.45, low: 0.3 }, { high: 0.55, low: 0.35 })).toBe("stricter");
  });

  it("says more flexible when Lumen would ask for less", () => {
    expect(describeChange({ high: 0.45, low: 0.3 }, { high: 0.38, low: 0.25 })).toBe("looser");
  });

  it("ignores differences nobody would notice", () => {
    expect(describeChange({ high: 0.45, low: 0.3 }, { high: 0.455, low: 0.3 })).toBe("same");
    expect(describeChange({ high: 0.45, low: 0.3 }, { high: 0.45, low: 0.3 })).toBe("same");
  });

  it("weighs both limits together", () => {
    expect(describeChange({ high: 0.45, low: 0.3 }, { high: 0.5, low: 0.25 })).toBe("same");
    expect(describeChange({ high: 0.45, low: 0.3 }, { high: 0.5, low: 0.3 })).toBe("stricter");
  });
});

describe("cardState", () => {
  it("asks for more answers, saying how many", () => {
    expect(cardState({ ...base, labels: 6, moreNeeded: 14 })).toEqual({ kind: "need-more", count: 14 });
  });

  it("has nothing to offer when it cannot learn from the answers yet", () => {
    expect(cardState({ ...base, labels: 30, moreNeeded: 0, suggested: null })).toEqual({ kind: "keep-going" });
  });

  it("offers the change once Lumen can suggest one", () => {
    expect(
      cardState({ ...base, labels: 25, moreNeeded: 0, suggested: { high: 0.6, low: 0.35 } }),
    ).toEqual({ kind: "ready", change: "stricter", customized: false });
    expect(
      cardState({ ...base, labels: 25, moreNeeded: 0, suggested: { high: 0.4, low: 0.25 }, customized: true }),
    ).toEqual({ kind: "ready", change: "looser", customized: true });
  });

  it("says it is already adjusted when the suggestion matches what it uses", () => {
    expect(
      cardState({ ...base, labels: 25, moreNeeded: 0, suggested: { high: 0.45, low: 0.3 }, customized: true }),
    ).toEqual({ kind: "ready", change: "same", customized: true });
  });
});
