import * as CheckboxPrimitive from "@radix-ui/react-checkbox";
import { Check } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "../../lib/utils";

/** The visible box is 28 px; the surrounding label (see ConsentDialog) is the >=44 px target. */
export function Checkbox({ className, ...props }: ComponentProps<typeof CheckboxPrimitive.Root>) {
  return (
    <CheckboxPrimitive.Root
      className={cn(
        "grid size-7 shrink-0 place-content-center rounded-sm border-2 border-border-strong bg-surface",
        "data-[state=checked]:border-primary data-[state=checked]:bg-primary data-[state=checked]:text-on-primary",
        "transition-colors duration-200",
        className,
      )}
      {...props}
    >
      <CheckboxPrimitive.Indicator className="animate-pop">
        <Check className="size-5" strokeWidth={3} aria-hidden />
      </CheckboxPrimitive.Indicator>
    </CheckboxPrimitive.Root>
  );
}
