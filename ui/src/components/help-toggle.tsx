import { ChevronDown, CircleHelp } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "../lib/utils";
import { Collapsible, CollapsibleContent } from "./ui/collapsible";
import * as CollapsiblePrimitive from "@radix-ui/react-collapsible";

interface HelpToggleProps {
  /** The button text, e.g. "How does this work?". */
  label: string;
  children: ReactNode;
  className?: string;
  /** Open from the start (use sparingly: the point is to keep the page calm). */
  defaultOpen?: boolean;
  /** Replaces the question-mark icon, for a button that is not really "help". */
  icon?: LucideIcon;
}

/** Help that stays out of the way until asked for: a small button that opens the explanation. */
export function HelpToggle({ label, children, className, defaultOpen = false, icon: Icon = CircleHelp }: HelpToggleProps) {
  return (
    <Collapsible defaultOpen={defaultOpen} className={className}>
      <CollapsiblePrimitive.Trigger className="group -ml-2 inline-flex min-h-11 items-center gap-2 rounded-md px-2 font-semibold text-primary transition-interactive hover:bg-primary-soft hover:text-on-primary-soft">
        <Icon className="size-5" aria-hidden />
        {label}
        <ChevronDown
          className={cn(
            "size-4 transition-[rotate] duration-[var(--duration-expand)] ease-[var(--ease-emphasized)] group-data-[state=open]:rotate-180",
          )}
          aria-hidden
        />
      </CollapsiblePrimitive.Trigger>
      <CollapsibleContent className="mt-2 space-y-3">{children}</CollapsibleContent>
    </Collapsible>
  );
}
