import { ImageOff, UserRound } from "lucide-react";
import { useState } from "react";

import { thumbUrl, type ThumbKind } from "../api";
import { cn } from "../lib/utils";

interface ThumbProps {
  kind: ThumbKind;
  /** `null` while there is nothing to show (a person with no photos yet). */
  id: number | null;
  /** Describes the picture; use "" when the text around it already says everything. */
  alt: string;
  /** Said by screen readers when there is no picture. */
  missingLabel: string;
  /** Visible words under the icon of the placeholder, for big pictures. */
  missingText?: string;
  /** Loads only when it scrolls near the screen; for long grids. */
  lazy?: boolean;
  className?: string;
}

/**
 * A face or photo thumbnail. When it cannot be shown (photo on an unplugged drive, not made
 * yet) a calm neutral placeholder stands in; nothing flashes, nothing breaks the layout.
 */
export function Thumb(props: ThumbProps) {
  return <ThumbImage key={`${props.kind}-${props.id}`} {...props} />;
}

function ThumbImage({ kind, id, alt, missingLabel, missingText, lazy, className }: ThumbProps) {
  const [failed, setFailed] = useState(false);
  if (id === null || failed) {
    const Icon = kind === "face" ? UserRound : ImageOff;
    return (
      <div
        role="img"
        aria-label={missingLabel}
        className={cn("grid place-content-center gap-1 bg-sunken text-center text-muted", className)}
      >
        <Icon aria-hidden className="mx-auto size-1/3 min-h-6 min-w-6 max-w-12" />
        {missingText && <span className="px-3 text-sm">{missingText}</span>}
      </div>
    );
  }
  return (
    <img
      src={thumbUrl(kind, id)}
      alt={alt}
      decoding="async"
      loading={lazy ? "lazy" : undefined}
      draggable={false}
      onError={() => setFailed(true)}
      className={cn("bg-sunken object-cover", className)}
    />
  );
}
