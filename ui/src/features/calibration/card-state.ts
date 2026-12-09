import type { CalibrationDto, Strictness } from "../../api";

export type Change = "stricter" | "looser" | "same";

/** Below this, the person would not notice any difference. */
const NOTICEABLE = 0.02;

/** Compares how demanding two settings are. The numbers themselves never reach the screen. */
export function describeChange(current: Strictness, suggested: Strictness): Change {
  const delta = (suggested.high ?? 0) - (current.high ?? 0) + ((suggested.low ?? 0) - (current.low ?? 0));
  if (Math.abs(delta) < NOTICEABLE) return "same";
  return delta > 0 ? "stricter" : "looser";
}

export type CardState =
  /** Not enough answers yet: only a hint of how many more. */
  | { kind: "need-more"; count: number }
  /** Enough answers, but Lumen cannot learn from them yet (all of one kind). */
  | { kind: "keep-going" }
  | { kind: "ready"; change: Change; customized: boolean };

export function cardState(calibration: CalibrationDto): CardState {
  if (calibration.moreNeeded > 0) return { kind: "need-more", count: calibration.moreNeeded };
  if (!calibration.suggested) return { kind: "keep-going" };
  return {
    kind: "ready",
    change: describeChange(calibration.current, calibration.suggested),
    customized: calibration.customized,
  };
}
