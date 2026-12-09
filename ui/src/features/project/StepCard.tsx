import { Check, ChevronDown, Circle, Loader2 } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { cn } from "../../lib/utils";
import type { StepStatus } from "./steps";

interface StepCardProps {
  id: string;
  number: number;
  title: string;
  /** One line shown when the card is closed. */
  summary: string;
  status: StepStatus;
  expanded: boolean;
  onToggle: () => void;
  children: ReactNode;
}

const badge: Record<StepStatus, string> = {
  done: "bg-success-soft text-success-ink",
  inProgress: "bg-primary-soft text-on-primary-soft",
  todo: "bg-sunken text-muted",
};

export function StepCard({ id, number, title, summary, status, expanded, onToggle, children }: StepCardProps) {
  const { t } = useTranslation();
  const statusLabel = t(`steps.status.${status}`);
  return (
    <section
      aria-labelledby={`${id}-title`}
      className={cn(
        "rounded-lg border bg-surface shadow-card transition-colors duration-200",
        expanded ? "border-primary" : "border-border",
      )}
    >
      <h2 id={`${id}-title`} className="m-0">
        <button
          type="button"
          aria-expanded={expanded}
          aria-controls={`${id}-panel`}
          onClick={onToggle}
          className="flex min-h-20 w-full items-center gap-4 rounded-lg px-5 py-4 text-left sm:px-6"
        >
          <StepMarker number={number} status={status} />
          <span className="min-w-0 flex-1">
            <span className="block text-sm text-muted">{t("steps.stepNumber", { n: number })}</span>
            <span className="block text-xl font-bold">{title}</span>
            {!expanded && <span className="block truncate text-muted">{summary}</span>}
          </span>
          <span
            className={cn(
              "inline-flex shrink-0 items-center gap-1.5 rounded-full px-3 py-1 text-sm font-semibold",
              badge[status],
            )}
          >
            {status === "done" && <Check className="size-4" strokeWidth={3} aria-hidden />}
            {status === "inProgress" && <Loader2 className="size-4 animate-spin" aria-hidden />}
            {status === "todo" && <Circle className="size-4" aria-hidden />}
            {statusLabel}
          </span>
          <ChevronDown
            aria-hidden
            className={cn("size-6 shrink-0 text-muted transition-transform duration-200", expanded && "rotate-180")}
          />
        </button>
      </h2>
      {expanded && (
        <div id={`${id}-panel`} className="animate-rise border-t border-border px-5 py-6 sm:px-6">
          {children}
        </div>
      )}
    </section>
  );
}

function StepMarker({ number, status }: { number: number; status: StepStatus }) {
  return (
    <span
      aria-hidden
      className={cn(
        "grid size-12 shrink-0 place-content-center rounded-full border-2 text-lg font-bold transition-colors duration-200",
        status === "done" && "border-success bg-success text-surface",
        status === "inProgress" && "border-primary bg-primary text-on-primary",
        status === "todo" && "border-border-strong text-muted",
      )}
    >
      {status === "done" ? <Check key="check" className="size-6 animate-pop" strokeWidth={3} /> : number}
    </span>
  );
}
