import * as CollapsiblePrimitive from "@radix-ui/react-collapsible";
import { ChevronDown } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "../../lib/utils";

export const Collapsible = CollapsiblePrimitive.Root;
export const CollapsibleContent = CollapsiblePrimitive.Content;

export function CollapsibleTrigger({
  className,
  children,
  ...props
}: ComponentProps<typeof CollapsiblePrimitive.Trigger>) {
  return (
    <CollapsiblePrimitive.Trigger
      className={cn(
        "group inline-flex min-h-11 items-center gap-2 rounded-md px-2 font-semibold text-ink hover:bg-sunken",
        className,
      )}
      {...props}
    >
      <ChevronDown
        className="size-5 transition-transform duration-200 group-data-[state=open]:rotate-180"
        aria-hidden
      />
      {children}
    </CollapsiblePrimitive.Trigger>
  );
}
