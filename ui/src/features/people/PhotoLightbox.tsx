import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { PhotoPreview } from "../../components/photo-preview";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../components/ui/dialog";

interface PhotoLightboxProps {
  /** The photo to show large; `null` keeps it closed. */
  path: string | null;
  title: string;
  onClose: () => void;
  /** Buttons under the picture (remove, replace). */
  children?: ReactNode;
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** One photo, big. Escape or the corner button close it. */
export function PhotoLightbox({
  path,
  title,
  onClose,
  children,
}: PhotoLightboxProps) {
  const { t } = useTranslation();
  return (
    <Dialog open={path !== null} onOpenChange={(open) => !open && onClose()}>
      <DialogContent
        closeLabel={t("common.close")}
        className="w-[min(94vw,52rem)]"
        aria-describedby={undefined}
      >
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription className="sr-only">
          {path ? fileName(path) : ""}
        </DialogDescription>
        {path && (
          <div className="mt-4 space-y-4">
            <PhotoPreview
              path={path}
              size={1400}
              loadingClassName="h-[50vh] w-full"
              alt={fileName(path)}
              className="mx-auto max-h-[60vh] w-auto max-w-full rounded-md bg-sunken object-contain"
            />
            <p
              className="truncate text-center font-mono text-muted"
              title={path}
            >
              {fileName(path)}
            </p>
            {children && (
              <div className="flex flex-wrap justify-center gap-3">
                {children}
              </div>
            )}
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
