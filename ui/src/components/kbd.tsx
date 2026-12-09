import type { ReactNode } from "react";

/**
 * A key cap, large enough to read, with a border that survives high-contrast modes. Inside a
 * button it is `decorative`: the button's name stays clean and carries `aria-keyshortcuts`.
 */
export function Kbd({ children, decorative = false }: { children: ReactNode; decorative?: boolean }) {
  return (
    <kbd
      aria-hidden={decorative || undefined}
      className="inline-flex min-h-7 min-w-7 items-center justify-center rounded-sm border-2 border-border-strong bg-surface px-1.5 font-sans text-sm font-bold text-ink"
    >
      {children}
    </kbd>
  );
}
