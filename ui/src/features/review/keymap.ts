/** What a key press means on the review screen. */
export type ReviewCommand =
  | { type: "yes" }
  /** "That is not them": asks who it is, or says "not on the list" when nobody else is suggested. */
  | { type: "not-them" }
  | { type: "nobody" }
  | { type: "skip" }
  | { type: "undo" }
  /** One of the other suggested people, counted from 0. */
  | { type: "pick"; index: number }
  | { type: "back" }
  | { type: "leave" };

export interface KeyInput {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  target: EventTarget | null;
}

export interface KeyContext {
  /** Picking who it is, after "that is not them". */
  choosing: boolean;
  /** Other people suggested besides the first one. */
  alternatives: number;
  /** There is a face on screen to answer about. */
  hasFace: boolean;
}

const MAX_NUMBER_KEYS = 3;

function isTextField(target: EventTarget | null): boolean {
  return target instanceof HTMLElement && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));
}

function isPressable(target: EventTarget | null): boolean {
  return target instanceof HTMLElement && (target.tagName === "BUTTON" || target.tagName === "A");
}

/**
 * The whole keyboard map in one place. Letters work wherever the focus is (except in a text
 * field); Enter is left to a focused button, so pressing it never answers twice.
 */
export function commandForKey(input: KeyInput, context: KeyContext): ReviewCommand | null {
  if (isTextField(input.target)) return null;
  const { key } = input;
  const lower = key.toLowerCase();
  const modified = input.ctrlKey || input.metaKey || input.altKey;

  if (modified) {
    return lower === "z" && (input.ctrlKey || input.metaKey) && !input.altKey ? { type: "undo" } : null;
  }
  if (lower === "u") return { type: "undo" };
  if (key === "Escape") return context.choosing ? { type: "back" } : { type: "leave" };
  if (!context.hasFace) return null;

  if (key === "Enter") return isPressable(input.target) ? null : { type: "yes" };
  if (lower === "y") return { type: "yes" };
  if (lower === "n") return context.choosing ? { type: "nobody" } : { type: "not-them" };
  if (lower === "s") return { type: "skip" };
  if (/^[1-9]$/.test(key)) {
    const index = Number(key) - 1;
    return index < Math.min(MAX_NUMBER_KEYS, context.alternatives) ? { type: "pick", index } : null;
  }
  return null;
}
