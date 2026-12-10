import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { api } from "../../api";
import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { useUpdateNotice } from "../../state/updates";

/**
 * A calm notice that a newer version exists. "Later" hides it until the app is opened again;
 * "Download" opens the download page (a fixed address chosen by the app, not by this window).
 */
export function UpdateBanner() {
  const { t } = useTranslation();
  const notice = useUpdateNotice();
  const [dismissed, setDismissed] = useState(false);
  const open = useMutation({ mutationFn: () => api.openDownloadPage() });

  if (!notice || dismissed) return null;
  return (
    <div className="mx-auto max-w-3xl px-4 pt-4">
      <Callout
        tone="info"
        title={t("updates.banner.title", { version: notice.version })}
        actions={
          <>
            <Button variant="primary" disabled={open.isPending} onClick={() => open.mutate()}>
              {t("updates.banner.download")}
            </Button>
            <Button variant="ghost" onClick={() => setDismissed(true)}>
              {t("updates.banner.later")}
            </Button>
          </>
        }
      >
        {notice.notes.trim() !== "" && (
          // Plain text only: the notes come from the internet, so they are never rendered as markup.
          <div
            tabIndex={0}
            role="region"
            aria-label={t("updates.banner.notes")}
            className="max-h-40 overflow-y-auto rounded-sm text-base whitespace-pre-wrap"
          >
            {notice.notes}
          </div>
        )}
        <Reveal show={open.isError}>
          <p role="alert" className="mt-2 font-semibold text-danger-ink">
            {t("updates.banner.openFailed")}
          </p>
        </Reveal>
      </Callout>
    </div>
  );
}
