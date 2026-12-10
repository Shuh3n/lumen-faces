import { Unplug } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { WaitingRoot } from "../../api";
import { AnimatedList } from "../../components/motion";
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
  return (
    <AnimatedList
      as="div"
      itemAs="div"
      gap="0.75rem"
      items={waiting}
      keyOf={(root) => String(root.rootId)}
      renderItem={(root) => (
        <Callout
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
      )}
    />
  );
}
