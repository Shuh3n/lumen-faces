import type { ReactNode, Ref } from "react";

import { Reveal } from "../../components/motion";
import { Checkbox } from "../../components/ui/checkbox";
import { cn } from "../../lib/utils";

interface ChoiceCardProps {
  id: string;
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  title: string;
  hint: string;
  art: ReactNode;
  /** Extra options that only make sense while the card is on. */
  children?: ReactNode;
  checkboxRef?: Ref<HTMLButtonElement>;
}

/**
 * A big toggle: the whole top of the card is one label (the click target is far above 44 px) over a
 * real checkbox, so the keyboard and screen readers get a normal "checkbox, checked" control.
 */
export function ChoiceCard({ id, checked, onCheckedChange, title, hint, art, children, checkboxRef }: ChoiceCardProps) {
  return (
    <div
      className={cn(
        "rounded-lg border-2 transition-interactive",
        checked ? "border-primary bg-primary-soft" : "border-border bg-surface hover:border-primary hover:bg-primary-soft/60",
      )}
    >
      <label htmlFor={id} className="flex min-h-24 cursor-pointer items-center gap-4 rounded-lg p-4">
        <span className="grid h-14 w-20 shrink-0 place-content-center rounded-md bg-surface">{art}</span>
        <span className="min-w-0 flex-1">
          <span className="block text-lg font-bold">{title}</span>
          <span className={cn("block", checked ? "text-on-primary-soft" : "text-muted")}>{hint}</span>
        </span>
        <Checkbox
          ref={checkboxRef}
          id={id}
          checked={checked}
          onCheckedChange={(value) => onCheckedChange(value === true)}
        />
      </label>
      <Reveal show={checked && Boolean(children)}>
        <div className="space-y-4 border-t border-primary/30 p-4">{children}</div>
      </Reveal>
    </div>
  );
}
