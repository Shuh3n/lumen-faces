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

/** Large, honest progress bar. Indeterminate (a gentle sheen) only while the total is unknown. */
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
          "h-full rounded-full bg-primary transition-[width] duration-300 ease-out",
          paused && "opacity-60",
        )}
        style={{ width: known ? `${Math.max(2, value)}%` : "35%" }}
      />
      {!known && (
        <div className="absolute inset-y-0 left-0 w-1/3 animate-[lumen-sheen_1.6s_ease-in-out_infinite] bg-glow/40" />
      )}
    </div>
  );
}
