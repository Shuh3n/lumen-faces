import { useEffect, useRef } from "react";

/**
 * Moves keyboard and screen-reader focus to an element when it appears. Used when a button is
 * replaced by a progress block: the button that had focus is gone, so focus would fall to <body>.
 */
export function useFocusOnMount<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  useEffect(() => {
    ref.current?.focus();
  }, []);
  return ref;
}

/** Smooth scrolling unless the person asked for less motion. */
export function scrollBehavior(): ScrollBehavior {
  const reduce = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  return reduce ? "auto" : "smooth";
}
