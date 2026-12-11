import { Check, ChevronDown, CircleEllipsis, Lock } from "lucide-react";
import type { ReactNode, Ref } from "react";
import { useTranslation } from "react-i18next";

import { Reveal } from "../../components/motion";
import { Spinner } from "../../components/ui/spinner";
import { cn } from "../../lib/utils";
import type { StepStatus } from "./steps";

interface StepCardProps {
  id: string;
  number: number;
  title: string;
  /** One line shown when the card is closed. */
  summary: string;
  status: StepStatus;
  /** Replaces the status word, e.g. "To check" for results that still need a look. */
  statusLabel?: string;
  /** The step's job is really running (spinner turns); otherwise "in progress" is a still icon. */
  working?: boolean;
  expanded: boolean;
  /** Not available yet: the card shows why and cannot be opened. */
  locked?: boolean;
  lockedHint?: string;
  onToggle: () => void;
  /** Lets the page move focus to this step's heading after a hand-off. */
  headingRef?: Ref<HTMLHeadingElement>;
  children: ReactNode;
}

const badge: Record<Exclude<StepStatus, "todo">, string> = {
  done: "bg-success-soft text-success-ink",
  inProgress: "bg-primary-soft text-on-primary-soft",
};

export function StepCard({
  id,
  number,
  title,
  summary,
  status,
  statusLabel,
  working = false,
  expanded,
  locked = false,
  lockedHint,
  onToggle,
  headingRef,
  children,
}: StepCardProps) {
  const { t } = useTranslation();
  const label = statusLabel ?? (status === "todo" ? null : t(`steps.status.${status}`));
  return (
    <section
      aria-labelledby={`${id}-title`}
      className={cn(
        "scroll-mt-4 rounded-lg border bg-surface shadow-card transition-interactive",
        expanded ? "border-primary" : "border-border",
        locked && "border-dashed bg-sunken shadow-none",
      )}
    >
      <h2 id={`${id}-title`} ref={headingRef} tabIndex={-1} className="m-0 rounded-lg outline-offset-0">
        <button
          type="button"
          aria-expanded={locked ? undefined : expanded}
          aria-controls={locked ? undefined : `${id}-panel`}
          aria-disabled={locked || undefined}
          onClick={locked ? undefined : onToggle}
          className={cn("flex min-h-20 w-full items-center gap-4 rounded-lg px-5 py-4 text-left transition-interactive sm:px-6", locked ? "cursor-not-allowed text-muted" : "hover:bg-primary-soft")}
        >
          <StepMarker number={number} status={status} locked={locked} />
          <span className="min-w-0 flex-1">
            <span className="block text-sm text-muted">{t("steps.stepNumber", { n: number })}</span>
            <span className="block text-xl font-bold">{title}</span>
            {locked ? (
              <span className="block text-muted">{lockedHint}</span>
            ) : (
              !expanded && <span className="block truncate text-muted">{summary}</span>
            )}
          </span>
          {status !== "todo" && label && (
            <span
              className={cn(
                "inline-flex shrink-0 items-center gap-1.5 rounded-full px-3 py-1 text-sm font-semibold",
                badge[status],
              )}
            >
              {status === "done" && <Check className="size-4" strokeWidth={3} aria-hidden />}
              {status === "inProgress" &&
                (working ? <Spinner className="size-4" /> : <CircleEllipsis className="size-4" aria-hidden />)}
              {label}
            </span>
          )}
          {locked ? (
            <Lock aria-hidden className="size-6 shrink-0 text-muted" />
          ) : (
          <ChevronDown
            aria-hidden
            className={cn("size-6 shrink-0 text-muted transition-[rotate] duration-[var(--duration-expand)] ease-[var(--ease-emphasized)]", expanded && "rotate-180")}
          />
          )}
        </button>
      </h2>
      <Reveal show={expanded && !locked}>
        <div id={`${id}-panel`} className="border-t border-border px-5 py-6 sm:px-6">
          {children}
        </div>
      </Reveal>
    </section>
  );
}

function StepMarker({ number, status, locked }: { number: number; status: StepStatus; locked: boolean }) {
  return (
    <span
      aria-hidden
      className={cn(
        "grid size-12 shrink-0 place-content-center rounded-full border-2 text-lg font-bold transition-interactive",
        status === "done" && "border-success bg-success text-surface",
        status === "inProgress" && "border-primary bg-primary text-on-primary",
        status === "todo" && "border-border-strong text-muted",
        locked && "border-dashed",
      )}
    >
      {status === "done" ? <Check key="check" className="size-6 animate-pop" strokeWidth={3} /> : number}
    </span>
  );
}
