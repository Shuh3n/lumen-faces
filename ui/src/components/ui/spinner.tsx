import { Hourglass, Loader2 } from "lucide-react";

import { cn } from "../../lib/utils";

/**
 * A spinning icon for work that is really happening. Under "reduce motion" it becomes a static
 * hourglass instead of freezing mid-turn; the text next to it carries the meaning either way.
 */
export function Spinner({ className }: { className?: string }) {
  return (
    <>
      <Loader2 aria-hidden className={cn("animate-spin motion-reduce:hidden", className)} />
      <Hourglass aria-hidden className={cn("hidden motion-reduce:block", className)} />
    </>
  );
}
