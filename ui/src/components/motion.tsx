import type { ElementType, ReactNode, Ref } from "react";

import { cn } from "../lib/utils";
import { type PresenceEntry, usePresenceItems } from "../lib/use-presence";

interface MotionItemProps {
  as?: ElementType;
  phase: PresenceEntry<unknown>["phase"];
  /** `collapse` animates the height too; `tile` only fades and scales (cells of a multi-column grid). */
  layout?: "collapse" | "tile";
  /** Space kept below the item, inside it, so it collapses together with the item. */
  gap?: string;
  className?: string;
  children: ReactNode;
}

function MotionItem({ as: Tag = "div", phase, layout = "collapse", gap, className, children }: MotionItemProps) {
  const leaving = phase === "exit";
  const body = gap ? <div style={{ paddingBottom: gap }}>{children}</div> : children;
  return (
    <Tag
      data-phase={phase}
      // A leaving item is already gone for assistive tech and for the keyboard.
      aria-hidden={leaving || undefined}
      inert={leaving || undefined}
      className={cn(layout === "tile" ? "motion-tile" : "motion-item", className)}
    >
      {layout === "tile" ? body : <div className="motion-clip">{body}</div>}
    </Tag>
  );
}

/**
 * Shows `children` while `show` is true. It opens with a height-and-fade entrance and, when `show`
 * turns false, keeps the last children mounted until the exit animation has played.
 * Pass the content only when it exists (`show={!!error}` with `{error && <Banner error={error} />}`):
 * the previous content is what stays on screen while it leaves.
 * Spacing: inside `space-y-*` parents the margin is animated away with the block, so nothing pops.
 * Inside a flex or grid parent with `gap-*` the gap cannot be animated: it disappears at the end of
 * the exit (a jump of at most one gap). Prefer `space-y-*` around a `Reveal`.
 */
export function Reveal({
  show,
  children,
  className,
  as,
}: {
  show: boolean;
  children: ReactNode;
  className?: string;
  as?: ElementType;
}) {
  const entries = usePresenceItems(show ? [children] : [], () => "content");
  return (
    <>
      {entries.map((entry) => (
        <MotionItem key={entry.key} as={as} phase={entry.phase} className={className}>
          {entry.item}
        </MotionItem>
      ))}
    </>
  );
}

/** A list whose items animate in when added and out when removed. Spacing comes from `gap`, not `space-y`. */
export function AnimatedList<T>({
  items,
  keyOf,
  renderItem,
  as: Tag = "ul",
  itemAs = "li",
  className,
  itemClassName,
  gap,
  layout = "collapse",
  "aria-label": ariaLabel,
  listRef,
}: {
  items: readonly T[];
  keyOf: (item: T) => string | number;
  renderItem: (item: T, index: number) => ReactNode;
  as?: ElementType;
  itemAs?: ElementType;
  className?: string;
  itemClassName?: string;
  /** Any CSS length: the space between items. Leave out for grids, which have their own `gap-*`. */
  gap?: string;
  layout?: "collapse" | "tile";
  "aria-label"?: string;
  listRef?: Ref<HTMLElement>;
}) {
  const entries = usePresenceItems(items, keyOf);
  const collapsing = layout === "collapse" && gap;
  if (entries.length === 0) return null;
  return (
    <Tag ref={listRef} aria-label={ariaLabel} className={className} style={collapsing ? { marginBottom: `calc(-1 * ${gap})` } : undefined}>
      {entries.map((entry, index) => (
        <MotionItem
          key={entry.key}
          as={itemAs}
          phase={entry.phase}
          layout={layout}
          gap={collapsing ? gap : undefined}
          className={itemClassName}
        >
          {renderItem(entry.item, index)}
        </MotionItem>
      ))}
    </Tag>
  );
}
