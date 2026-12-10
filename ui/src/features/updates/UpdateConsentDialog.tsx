import { useTranslation } from "react-i18next";

import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "../../components/ui/dialog";
import { useSaveUpdateConsent, useUpdateConsent } from "../../state/updates";

/**
 * Asked once, on the first launch: may Lumen look for new versions? Lumen works offline, so
 * nothing is checked until the person says yes. There is no way to close it without answering.
 */
export function UpdateConsentDialog() {
  const { t } = useTranslation();
  const consent = useUpdateConsent();
  const save = useSaveUpdateConsent();

  return (
    <Dialog open={consent.data === "unanswered"}>
      <DialogContent
        aria-describedby="update-consent-text"
        onEscapeKeyDown={(event) => event.preventDefault()}
        onInteractOutside={(event) => event.preventDefault()}
      >
        <DialogTitle>{t("updates.consent.title")}</DialogTitle>
        <DialogDescription id="update-consent-text">{t("updates.consent.explain")}</DialogDescription>
        <p className="mt-3 text-muted">{t("updates.consent.privacy")}</p>
        <p className="mt-3 text-muted">{t("updates.consent.later")}</p>

        <Reveal show={save.isError}>
          <p role="alert" className="mt-3 font-semibold text-danger-ink">
            {t("updates.saveFailed")}
          </p>
        </Reveal>

        <div className="mt-6 flex flex-col-reverse gap-3 sm:flex-row sm:justify-end">
          <Button variant="ghost" disabled={save.isPending} onClick={() => save.mutate(false)}>
            {t("updates.consent.no")}
          </Button>
          <Button variant="primary" size="lg" disabled={save.isPending} onClick={() => save.mutate(true)}>
            {t("updates.consent.yes")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
