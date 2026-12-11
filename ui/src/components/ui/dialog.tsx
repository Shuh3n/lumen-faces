import * as DialogPrimitive from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "../../lib/utils";

export const Dialog = DialogPrimitive.Root;
export const DialogTrigger = DialogPrimitive.Trigger;
export const DialogClose = DialogPrimitive.Close;

export function DialogContent({
  className,
  children,
  closeLabel,
  ...props
}: ComponentProps<typeof DialogPrimitive.Content> & {
  /** Label of the corner close button. Leave out when the dialog has its own single cancel path. */
  closeLabel?: string;
}) {
  return (
    <DialogPrimitive.Portal>
      <DialogPrimitive.Overlay data-motion-overlay
        className="fixed inset-0 z-40 bg-black/55 motion-overlay" />
      <DialogPrimitive.Content
        className={cn(
          "fixed top-1/2 left-1/2 z-50 w-[min(92vw,34rem)] -translate-x-1/2 -translate-y-1/2",
          "motion-dialog rounded-lg border border-border bg-surface shadow-card",
          className,
        )}
        {...props}
      >
        {/* The scroll area is inside the frame and padded, so a focus ring on an edge element (the
            first one gets focus while the dialog is still scaling in) is never clipped. */}
        <div className="scroll-thin max-h-[90vh] overflow-y-auto rounded-lg p-6 sm:p-8">{children}</div>
        {closeLabel && (
          <DialogPrimitive.Close
            aria-label={closeLabel}
            className="absolute top-3 right-3 grid min-h-11 min-w-11 place-content-center rounded-md text-muted transition-interactive hover:bg-primary-soft hover:text-on-primary-soft"
          >
            <X className="size-6" aria-hidden />
          </DialogPrimitive.Close>
        )}
      </DialogPrimitive.Content>
    </DialogPrimitive.Portal>
  );
}

export function DialogTitle({ className, ...props }: ComponentProps<typeof DialogPrimitive.Title>) {
  return <DialogPrimitive.Title className={cn("pr-10 text-xl font-bold", className)} {...props} />;
}

export function DialogDescription({
  className,
  ...props
}: ComponentProps<typeof DialogPrimitive.Description>) {
  return <DialogPrimitive.Description className={cn("mt-2 text-muted", className)} {...props} />;
}
