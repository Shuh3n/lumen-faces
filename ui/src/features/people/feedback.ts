import type { PhotoFeedback, PhotoResult } from "../../api";

type Problem = Exclude<PhotoResult, "accepted">;

/** Translation keys for each way a reference photo can fail, in friendly words. */
export const hintKey = {
  noFace: "people.hint.noFace",
  multipleFaces: "people.hint.multipleFaces",
  tooSmall: "people.hint.tooSmall",
  unreadable: "people.hint.unreadable",
} as const satisfies Record<Problem, string>;

export function isProblem(feedback: PhotoFeedback): feedback is PhotoFeedback & { result: Problem } {
  return feedback.result !== "accepted";
}

/** "001_Ana_Perez" folder names may arrive with underscores; people read spaces. */
export function displayName(name: string): string {
  return name.replace(/_/g, " ").trim();
}

/** True when someone could not be added at all and needs another photo. */
export function hasProblems(people: readonly { outcome: string }[] | null): boolean {
  return people?.some((p) => p.outcome === "noUsablePhoto") ?? false;
}

/** Counts for the summary line: people added (or already there) and people who need another photo. */
export function summarizeEnrollment(people: readonly { outcome: string }[]): { ok: number; bad: number } {
  const bad = people.filter((p) => p.outcome === "noUsablePhoto").length;
  return { ok: people.length - bad, bad };
}
