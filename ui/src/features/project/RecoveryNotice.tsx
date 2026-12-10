import { useTranslation } from "react-i18next";

import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";

interface RecoveryNoticeProps {
  /** Unix seconds of the safety copy that was used; `null` when unknown. */
  restoredAt: number | null;
  onDismiss: () => void;
}

/** Shown after Lumen repaired a damaged project from its safety copy. Calm, with one way to dismiss. */
export function RecoveryNotice({ restoredAt, onDismiss }: RecoveryNoticeProps) {
  const { t, i18n } = useTranslation();
  const date =
    restoredAt === null
      ? null
      : new Date(restoredAt * 1000).toLocaleDateString(i18n.language, { day: "numeric", month: "long", year: "numeric" });
  return (
    <Callout
      tone="warn"
      title={t("recovery.title")}
      actions={
        <Button variant="secondary" onClick={onDismiss}>
          {t("recovery.dismiss")}
        </Button>
      }
    >
      {date ? t("recovery.body", { date }) : t("recovery.bodyNoDate")}
    </Callout>
  );
}
