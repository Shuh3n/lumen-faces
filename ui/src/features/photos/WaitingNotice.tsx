import { Unplug } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { WaitingRoot } from "../../api";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";

interface WaitingNoticeProps {
  /** Folders that could not be reached during the run, with the photos that wait for them. */
  waiting: WaitingRoot[];
  /** Points the folder at its new place (the drive got another letter, the folder moved). */
  onRemap: (rootId: number) => void;
  /** Tries again where the folder was (the drive is plugged back in). */
  onLookAgain: () => void;
  disabled: boolean;
}

/** A calm notice: those photos are not lost, they wait for their drive. */
export function WaitingNotice({ waiting, onRemap, onLookAgain, disabled }: WaitingNoticeProps) {
  const { t } = useTranslation();
  if (waiting.length === 0) return null;
  return (
    <div className="space-y-3">
      {waiting.map((root) => (
        <Callout
          key={root.rootId}
          tone="warn"
          title={t("photos.waiting.title", { count: root.photos, name: root.label })}
          actions={
            <>
              <Button variant="secondary" disabled={disabled} onClick={() => onRemap(root.rootId)}>
                <Unplug aria-hidden />
                {t("photos.remap")}
              </Button>
              <Button variant="ghost" disabled={disabled} onClick={onLookAgain}>
                {t("photos.problems.lookAgain")}
              </Button>
            </>
          }
        >
          {t("photos.waiting.help")}
        </Callout>
      ))}
    </div>
  );
}
