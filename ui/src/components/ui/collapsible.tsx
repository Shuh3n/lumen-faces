import * as CollapsiblePrimitive from "@radix-ui/react-collapsible";
import { ChevronDown } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "../../lib/utils";

export const Collapsible = CollapsiblePrimitive.Root;

/**
 * Opens and closes with a grid-rows (0fr to 1fr) and fade animation, both ways: Radix keeps it
 * mounted until the exit has played. The side gutter keeps focus rings from being clipped by the
 * overflow the animation needs; `className` styles the inner box.
 */
export function CollapsibleContent({
  className,
  children,
  ...props
}: ComponentProps<typeof CollapsiblePrimitive.Content>) {
  return (
    <CollapsiblePrimitive.Content className="motion-collapsible" {...props}>
      <div className="min-h-0 -mx-2 overflow-hidden px-2">
        <div className={className}>{children}</div>
      </div>
    </CollapsiblePrimitive.Content>
  );
}

export function CollapsibleTrigger({
  className,
  children,
  ...props
}: ComponentProps<typeof CollapsiblePrimitive.Trigger>) {
  return (
    <CollapsiblePrimitive.Trigger
      className={cn(
        "group inline-flex min-h-11 items-center gap-2 rounded-md px-2 font-semibold text-ink transition-interactive hover:bg-primary-soft hover:text-on-primary-soft",
        className,
      )}
      {...props}
    >
      <ChevronDown
        className="size-5 transition-[rotate] duration-[var(--duration-expand)] ease-[var(--ease-emphasized)] group-data-[state=open]:rotate-180"
        aria-hidden
      />
      {children}
    </CollapsiblePrimitive.Trigger>
  );
}
