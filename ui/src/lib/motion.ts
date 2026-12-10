/** Mirrors `--duration-leave` and `--duration-expand` in styles.css, plus a small safety margin. */
export const EXIT_MS = 200;
export const ENTER_MS = 260;
/** Mirrors `--duration-lang`: one half of the language cross-fade. */
export const LANG_FADE_MS = 160;

/**
 * Whether JavaScript-driven exit animations should run. Off for people who asked for less motion,
 * and wherever `matchMedia` does not exist (tests, very old webviews): there, things simply appear
 * and disappear at once, so nothing ever waits for an `animationend` that will not come.
 */
export function motionEnabled(): boolean {
  if (typeof globalThis.matchMedia !== "function") return false;
  return !globalThis.matchMedia("(prefers-reduced-motion: reduce)").matches;
}
