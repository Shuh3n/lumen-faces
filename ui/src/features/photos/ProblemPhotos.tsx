import { AlertTriangle, Info } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { PhotoCounts } from "../../api";
import { Button } from "../../components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "../../components/ui/collapsible";

interface ProblemPhotosProps {
  counts: Pick<PhotoCounts, "failed" | "unsupported" | "missing">;
  /** Things worth knowing that are not problems: repeated photos and photos that left their folder. */
  notes?: { duplicates: number; stale: number };
  /** Looks for the photos again (useful when a drive was unplugged). */
  onRescan: () => void;
  disabled: boolean;
}

/** Problem photos in plain language. Nothing here is alarming: the rest of the work went on. */
export function ProblemPhotos({ counts, notes, onRescan, disabled }: ProblemPhotosProps) {
  const { t } = useTranslation();
  const total = counts.failed + counts.unsupported + counts.missing;
  const duplicates = notes?.duplicates ?? 0;
  const stale = notes?.stale ?? 0;
  if (total + duplicates + stale === 0) return null;
  // Only notes, no problems: a calmer look, because nothing went wrong.
  const onlyNotes = total === 0;

  return (
    <Collapsible
      className={onlyNotes ? "rounded-md bg-primary-soft p-4 text-on-primary-soft" : "rounded-md bg-warn-soft p-4 text-warn-ink"}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="flex items-center gap-2 font-semibold">
          {onlyNotes ? (
            <Info className="size-6 shrink-0" aria-hidden />
          ) : (
            <AlertTriangle className="size-6 shrink-0" aria-hidden />
          )}
          {onlyNotes ? t("photos.problems.notesTitle") : t("photos.problems.title", { count: total })}
        </p>
        <CollapsibleTrigger>{t("photos.problems.toggle")}</CollapsibleTrigger>
      </div>
      <CollapsibleContent>
        <ul className="mt-3 space-y-3 border-t border-current/30 pt-3">
          {counts.failed > 0 && (
            <li>
              <p className="font-semibold">{t("photos.problems.failed", { count: counts.failed })}</p>
              <p>{t("photos.problems.failedWhy")}</p>
            </li>
          )}
          {counts.unsupported > 0 && (
            <li>
              <p className="font-semibold">{t("photos.problems.unsupported", { count: counts.unsupported })}</p>
              <p>{t("photos.problems.unsupportedWhy")}</p>
            </li>
          )}
          {counts.missing > 0 && (
            <li className="space-y-2">
              <p className="font-semibold">{t("photos.problems.missing", { count: counts.missing })}</p>
              <p>{t("photos.problems.missingWhy")}</p>
              <Button variant="secondary" onClick={onRescan} disabled={disabled}>
                {t("photos.problems.lookAgain")}
              </Button>
            </li>
          )}
          {duplicates > 0 && (
            <li>
              <p className="font-semibold">{t("photos.problems.duplicates", { count: duplicates })}</p>
              <p>{t("photos.problems.duplicatesWhy")}</p>
            </li>
          )}
          {stale > 0 && (
            <li>
              <p className="font-semibold">{t("photos.problems.stale", { count: stale })}</p>
              <p>{t("photos.problems.staleWhy")}</p>
            </li>
          )}
        </ul>
      </CollapsibleContent>
    </Collapsible>
  );
}
