import { AlertTriangle, CheckCircle2, Info, XCircle } from "lucide-react";
import type { HTMLAttributes, ReactNode } from "react";

import { cn } from "../../lib/utils";

type Tone = "info" | "success" | "warn" | "error";

const tones: Record<Tone, { box: string; icon: ReactNode }> = {
  info: { box: "bg-primary-soft text-on-primary-soft", icon: <Info aria-hidden /> },
  success: { box: "bg-success-soft text-success-ink", icon: <CheckCircle2 aria-hidden /> },
  warn: { box: "bg-warn-soft text-warn-ink", icon: <AlertTriangle aria-hidden /> },
  error: { box: "bg-danger-soft text-danger-ink", icon: <XCircle aria-hidden /> },
};

interface CalloutProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  tone?: Tone;
  title?: ReactNode;
  /** Optional action area (a button), shown under the text. */
  actions?: ReactNode;
}

/** A calm notice. Errors are announced to screen readers; everything else is a polite status. */
export function Callout({ tone = "info", title, actions, className, children, ...props }: CalloutProps) {
  const { box, icon } = tones[tone];
  return (
    <div
      role={tone === "error" ? "alert" : "status"}
      className={cn("flex gap-3 rounded-md p-4 [&>svg]:mt-0.5 [&>svg]:size-6 [&>svg]:shrink-0", box, className)}
      {...props}
    >
      {icon}
      <div className="min-w-0 flex-1 space-y-2">
        {title && <p className="font-semibold">{title}</p>}
        {children && <div>{children}</div>}
        {actions && <div className="flex flex-wrap gap-2 pt-1">{actions}</div>}
      </div>
    </div>
  );
}
