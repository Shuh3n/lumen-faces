import { Slot } from "@radix-ui/react-slot";
import { cva, type VariantProps } from "class-variance-authority";
import type { ButtonHTMLAttributes, Ref } from "react";

import { cn } from "../../lib/utils";

export const buttonVariants = cva(
  [
    "inline-flex items-center justify-center gap-2 rounded-md font-semibold select-none",
    "transition-interactive press lift disabled:cursor-not-allowed",
    // Disabled is a flat, clearly different color (never opacity) that still reads at 4.5:1.
    "disabled:border-disabled-bg disabled:bg-disabled-bg disabled:text-disabled-ink disabled:shadow-none",
    "[&_svg]:size-5 [&_svg]:shrink-0",
  ],
  {
    variants: {
      variant: {
        // The one dominant action on a screen.
        primary:
          "bg-primary text-on-primary shadow-card hover:bg-primary-hover hover:shadow-[0_8px_18px_-6px_color-mix(in_srgb,var(--primary)_55%,transparent)]",
        secondary:
          "border-2 border-border-strong bg-surface text-ink hover:border-primary hover:bg-primary-soft hover:text-on-primary-soft",
        ghost: "text-ink hover:bg-primary-soft hover:text-on-primary-soft",
        danger:
          "border-2 border-danger bg-surface text-danger hover:border-danger-ink hover:bg-danger-soft hover:text-danger-ink",
      },
      size: {
        default: "min-h-11 px-5 text-base",
        lg: "min-h-14 px-8 text-lg [&_svg]:size-6",
        icon: "min-h-11 min-w-11 px-2",
      },
    },
    defaultVariants: { variant: "secondary", size: "default" },
  },
);

export interface ButtonProps
  extends ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {
  asChild?: boolean;
  ref?: Ref<HTMLButtonElement>;
}

export function Button({ className, variant, size, asChild = false, type, ref, ...props }: ButtonProps) {
  const Comp = asChild ? Slot : "button";
  return (
    <Comp
      ref={ref}
      type={asChild ? undefined : (type ?? "button")}
      className={cn(buttonVariants({ variant, size }), className)}
      {...props}
    />
  );
}
