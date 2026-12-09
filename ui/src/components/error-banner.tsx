import { useTranslation } from "react-i18next";

import type { UserError } from "../lib/errors";
import { Button } from "./ui/button";
import { Callout } from "./ui/callout";

interface ErrorBannerProps {
  error: UserError;
  /** One action that fixes it, when there is one ("Try again", "Choose another folder"). */
  actionLabel?: string;
  onAction?: () => void;
  onDismiss?: () => void;
}

/** The only way errors are shown: the sentence, one action. Never a code or a stack trace. */
export function ErrorBanner({ error, actionLabel, onAction, onDismiss }: ErrorBannerProps) {
  const { t } = useTranslation();
  const text = error.code === "busy" ? t("errors.busy") : error.message || t("errors.generic");
  return (
    <Callout
      tone="error"
      actions={
        <>
          {actionLabel && onAction && (
            <Button variant="secondary" onClick={onAction}>
              {actionLabel}
            </Button>
          )}
          {onDismiss && (
            <Button variant="ghost" onClick={onDismiss}>
              {t("common.dismiss")}
            </Button>
          )}
        </>
      }
    >
      {text}
    </Callout>
  );
}
