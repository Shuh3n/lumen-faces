import { cn } from "../../lib/utils";

interface ProgressProps {
  /** 0–100, or `null` while the total is not known yet. */
  value: number | null;
  label: string;
  /** Text read by screen readers, e.g. "1,230 of 3,000 photos". */
  valueText?: string;
  className?: string;
  paused?: boolean;
}

/**
 * Large, honest progress bar. Indeterminate (a gentle sheen) only while the total is unknown,
 * and only when motion is welcome. Paused is a different color, never a faded one.
 */
export function Progress({ value, label, valueText, className, paused = false }: ProgressProps) {
  const known = value !== null;
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={known ? Math.round(value) : undefined}
      aria-valuetext={valueText}
      className={cn("relative h-5 w-full overflow-hidden rounded-full bg-sunken", "border border-border", className)}
    >
      <div
        className={cn(
          // Moves with transform, not width: no layout work on every tick, even on a slow PC.
          "h-full w-full rounded-full transition-transform duration-300 ease-out",
          paused ? "bg-border-strong" : "bg-primary",
          // Unknown total: a partial bar plus sheen; with reduced motion, a plain full neutral bar.
          !known && "-translate-x-[65%] motion-reduce:translate-x-0 motion-reduce:bg-border-strong",
        )}
        style={known ? { transform: `translateX(${Math.max(2, Math.min(100, value)) - 100}%)` } : undefined}
      />
      {!known && (
        <div className="absolute inset-y-0 left-0 w-1/3 animate-[lumen-sheen_1.6s_ease-in-out_infinite] bg-glow/40 motion-reduce:hidden" />
      )}
    </div>
  );
}
