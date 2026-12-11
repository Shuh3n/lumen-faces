import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Checkbox } from "../../components/ui/checkbox";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "../../components/ui/dialog";

interface ConsentDialogProps {
  open: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

const GUIDE_STEPS = ["step1", "step2", "step3"] as const;

/** Shown on every project creation: consent must cover face recognition, not only photography. */
export function ConsentDialog({ open, onConfirm, onCancel }: ConsentDialogProps) {
  const { t } = useTranslation();
  const [agreed, setAgreed] = useState(false);
  const [missing, setMissing] = useState(false);
  const checkbox = useRef<HTMLButtonElement>(null);

  function reset() {
    setAgreed(false);
    setMissing(false);
  }

  function cancel() {
    reset();
    onCancel();
  }

  function submit() {
    // Continue stays pressable: a greyed-out button explains nothing. Say what is missing instead.
    if (!agreed) {
      setMissing(true);
      checkbox.current?.focus();
      return;
    }
    reset();
    onConfirm();
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) cancel();
      }}
    >
      {/* No corner X: "Cancel" is the one way out (Escape works too). */}
      <DialogContent>
        <DialogTitle>{t("projects.consent.title")}</DialogTitle>
        <DialogDescription>{t("projects.consent.intro")}</DialogDescription>

        <section aria-labelledby="guide-title" className="mt-5 space-y-3">
          <h3 id="guide-title" className="font-bold">
            {t("projects.guide.title")}
          </h3>
          <ol className="space-y-3">
            {GUIDE_STEPS.map((step, index) => (
              <li key={step} className="flex gap-3">
                <span
                  aria-hidden
                  className="grid size-7 shrink-0 place-content-center rounded-full bg-primary font-bold text-on-primary"
                >
                  {index + 1}
                </span>
                <span className="min-w-0">
                  <span className="block font-semibold">{t(`projects.guide.${step}Title`)}</span>
                  <span className="block text-muted">{t(`projects.guide.${step}Body`)}</span>
                </span>
              </li>
            ))}
          </ol>
          <p className="rounded-md bg-primary-soft p-3 text-on-primary-soft">{t("projects.guide.noZip")}</p>
        </section>

        <label htmlFor="consent" className="mt-5 flex min-h-11 items-start gap-3 rounded-md border-2 border-transparent bg-sunken p-4 transition-interactive hover:border-primary hover:bg-primary-soft">
          <Checkbox
            ref={checkbox}
            id="consent"
            checked={agreed}
            aria-describedby={missing ? "consent-error" : undefined}
            aria-invalid={missing && !agreed ? true : undefined}
            onCheckedChange={(value) => {
              setAgreed(value === true);
              if (value === true) setMissing(false);
            }}
          />
          <span>{t("projects.consent.checkbox")}</span>
        </label>
        <Reveal show={missing && !agreed}>
          <p id="consent-error" role="alert" className="mt-2 font-semibold text-danger-ink">
            {t("projects.consent.mustTick")}
          </p>
        </Reveal>
        <p className="mt-3 text-muted">{t("projects.consent.note")}</p>

        <div className="mt-6 flex flex-col-reverse gap-3 sm:flex-row sm:justify-end">
          <Button variant="ghost" onClick={cancel}>
            {t("projects.consent.cancel")}
          </Button>
          <Button variant="primary" size="lg" onClick={submit}>
            {t("projects.consent.continue")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
