import { Check, FolderOpen, Unplug } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { RootInfo } from "../../api";
import { AnimatedList } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { cn } from "../../lib/utils";
import { RemoveRootButton } from "./RemoveRootButton";

interface RootListProps {
  roots: RootInfo[];
  disabled: boolean;
  onRemap: (id: number) => void;
  onRemove: (id: number) => void;
}

export function RootList({ roots, disabled, onRemap, onRemove }: RootListProps) {
  const { t } = useTranslation();
  if (roots.length === 0) return null;
  return (
    <div className="space-y-2">
      <h3 className="text-lg font-bold">{t("photos.rootsTitle")}</h3>
      <AnimatedList
        className="divide-y divide-border rounded-md border border-border"
        items={roots}
        keyOf={(root) => root.id}
        renderItem={(root) => (
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3">
            <FolderOpen className="size-6 shrink-0 text-primary" aria-hidden />
            <div className="min-w-0 flex-1">
              <p className="truncate font-semibold">{root.label}</p>
              <p className="truncate text-muted" title={root.path}>
                {root.path}
              </p>
              {!root.available && <p className="mt-1 text-warn-ink">{t("photos.notConnectedHelp")}</p>}
            </div>
            <span
              className={cn(
                "inline-flex items-center gap-1.5 rounded-full px-3 py-0.5 font-semibold",
                root.available ? "bg-success-soft text-success-ink" : "bg-warn-soft text-warn-ink",
              )}
            >
              {root.available ? (
                <Check className="size-4" strokeWidth={3} aria-hidden />
              ) : (
                <Unplug className="size-4" aria-hidden />
              )}
              {root.available ? t("photos.connected") : t("photos.notConnected")}
            </span>
            {!root.available && (
              <Button variant="secondary" disabled={disabled} onClick={() => onRemap(root.id)}>
                {t("photos.remap")}
              </Button>
            )}
            <RemoveRootButton label={root.label} disabled={disabled} onConfirm={() => onRemove(root.id)} />
          </div>
        )}
      />
    </div>
  );
}
