import { useQuery } from "@tanstack/react-query";
import { ImageOff } from "lucide-react";

import { api } from "../api";
import { cn } from "../lib/utils";

interface PhotoPreviewProps {
  /** Full path of a JPG or PNG file. */
  path: string;
  /** Longest side of the picture to make, in pixels. */
  size?: number;
  alt: string;
  className?: string;
  /** Extra classes while it loads, to keep the room the picture will take (no jump when it arrives). */
  loadingClassName?: string;
}

/** A small picture of a file on this computer. Shows a calm placeholder while it loads or if it cannot. */
export function PhotoPreview({
  path,
  size = 192,
  alt,
  className,
  loadingClassName,
}: PhotoPreviewProps) {
  const preview = useQuery({
    queryKey: ["photo-preview", path, size],
    queryFn: () => api.previewImage(path, size),
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  });
  if (preview.data) {
    return (
      <img
        src={preview.data}
        alt={alt}
        className={cn("animate-fade object-cover", className)}
        draggable={false}
      />
    );
  }
  return (
    <div
      role={preview.isError ? "img" : undefined}
      aria-label={preview.isError ? alt : undefined}
      aria-hidden={preview.isError ? undefined : true}
      className={cn(
        "grid place-content-center bg-sunken text-muted",
        !preview.isError && "animate-pulse",
        className,
        loadingClassName,
      )}
    >
      {preview.isError && <ImageOff className="size-6" aria-hidden />}
    </div>
  );
}
