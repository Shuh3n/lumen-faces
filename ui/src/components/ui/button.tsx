import { Slot } from "@radix-ui/react-slot";
import { cva, type VariantProps } from "class-variance-authority";
import type { ButtonHTMLAttributes, Ref } from "react";

import { cn } from "../../lib/utils";

export const buttonVariants = cva(
  [
    "inline-flex items-center justify-center gap-2 rounded-md font-semibold select-none",
    "transition-colors duration-200 disabled:cursor-not-allowed",
    // Disabled is a flat, clearly different color (never opacity) that still reads at 4.5:1.
    "disabled:border-disabled-bg disabled:bg-disabled-bg disabled:text-disabled-ink disabled:shadow-none",
    "[&_svg]:size-5 [&_svg]:shrink-0",
  ],
  {
    variants: {
      variant: {
        // The one dominant action on a screen.
        primary: "bg-primary text-on-primary shadow-card hover:bg-primary-hover",
        secondary:
          "border-2 border-border-strong bg-surface text-ink hover:bg-sunken",
        ghost: "text-ink hover:bg-sunken",
        danger: "border-2 border-danger bg-surface text-danger hover:bg-danger-soft",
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
