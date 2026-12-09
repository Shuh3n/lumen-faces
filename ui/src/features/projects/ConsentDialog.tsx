import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../../components/ui/button";
import { Checkbox } from "../../components/ui/checkbox";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "../../components/ui/dialog";

interface ConsentDialogProps {
  open: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/** Shown on every project creation: consent must cover face recognition, not only photography. */
export function ConsentDialog({ open, onConfirm, onCancel }: ConsentDialogProps) {
  const { t } = useTranslation();
  const [agreed, setAgreed] = useState(false);

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) {
          setAgreed(false);
          onCancel();
        }
      }}
    >
      <DialogContent closeLabel={t("common.close")}>
        <DialogTitle>{t("projects.consent.title")}</DialogTitle>
        <DialogDescription>{t("projects.consent.intro")}</DialogDescription>

        <label htmlFor="consent" className="mt-5 flex min-h-11 items-start gap-3 rounded-md bg-sunken p-4">
          <Checkbox id="consent" checked={agreed} onCheckedChange={(value) => setAgreed(value === true)} />
          <span>{t("projects.consent.checkbox")}</span>
        </label>
        <p className="mt-3 text-muted">{t("projects.consent.note")}</p>

        <div className="mt-6 flex flex-col-reverse gap-3 sm:flex-row sm:justify-end">
          <Button
            variant="ghost"
            onClick={() => {
              setAgreed(false);
              onCancel();
            }}
          >
            {t("projects.consent.cancel")}
          </Button>
          <Button
            variant="primary"
            size="lg"
            disabled={!agreed}
            onClick={() => {
              setAgreed(false);
              onConfirm();
            }}
          >
            {t("projects.consent.continue")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
