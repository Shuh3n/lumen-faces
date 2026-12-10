import { ShieldCheck } from "lucide-react";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Checkbox } from "../../components/ui/checkbox";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "../../components/ui/dialog";
import { Spinner } from "../../components/ui/spinner";

export type PurgeStatus = "idle" | "working" | "done" | "error";

interface PurgeDialogProps {
  open: boolean;
  status: PurgeStatus;
  /** What was forgotten, once done. */
  result?: { faces: number; referencePhotos: number } | null;
  /** The reason it failed, in a sentence. */
  errorMessage?: string | null;
  onConfirm: () => void;
  /** Closes the dialog (before, or after, deleting). */
  onClose: () => void;
}

const DELETED = ["deleted1", "deleted2", "deleted3", "deleted4"] as const;
const KEPT = ["kept1", "kept2", "kept3"] as const;

/**
 * "Delete the face data": says in plain words what goes and what stays, that it cannot be undone,
 * and asks for an explicit tick. The safe choice (keep everything) is the prominent button.
 */
export function PurgeDialog({ open, status, result, errorMessage, onConfirm, onClose }: PurgeDialogProps) {
  const { t } = useTranslation();
  const [agreed, setAgreed] = useState(false);
  const [missing, setMissing] = useState(false);
  const checkbox = useRef<HTMLButtonElement>(null);
  const working = status === "working";

  function close() {
    if (working) return;
    setAgreed(false);
    setMissing(false);
    onClose();
  }

  function submit() {
    // The button stays pressable: a greyed-out one would not say why. Say what is missing instead.
    if (!agreed) {
      setMissing(true);
      checkbox.current?.focus();
      return;
    }
    onConfirm();
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) close();
      }}
    >
      <DialogContent aria-describedby="purge-intro">
        {status === "done" ? (
          <>
            <DialogTitle className="flex items-center gap-2">
              <ShieldCheck className="size-7 text-success" aria-hidden />
              {t("privacy.purge.doneTitle")}
            </DialogTitle>
            <DialogDescription id="purge-intro" className="text-ink">
              {t("privacy.purge.doneBody", { faces: result?.faces ?? 0, photos: result?.referencePhotos ?? 0 })}
            </DialogDescription>
            <div className="mt-6 flex justify-end">
              <Button variant="primary" size="lg" onClick={close}>
                {t("privacy.purge.close")}
              </Button>
            </div>
          </>
        ) : (
          <>
            <DialogTitle>{t("privacy.purge.title")}</DialogTitle>
            <DialogDescription id="purge-intro">{t("privacy.purge.intro")}</DialogDescription>

            <div className="mt-5 space-y-4">
              <section aria-labelledby="purge-deleted">
                <h3 id="purge-deleted" className="font-bold text-danger-ink">
                  {t("privacy.purge.deletedTitle")}
                </h3>
                <ul className="mt-1 list-disc space-y-1 pl-6">
                  {DELETED.map((key) => (
                    <li key={key}>{t(`privacy.purge.${key}`)}</li>
                  ))}
                </ul>
              </section>
              <section aria-labelledby="purge-kept">
                <h3 id="purge-kept" className="font-bold text-success-ink">
                  {t("privacy.purge.keptTitle")}
                </h3>
                <ul className="mt-1 list-disc space-y-1 pl-6">
                  {KEPT.map((key) => (
                    <li key={key}>{t(`privacy.purge.${key}`)}</li>
                  ))}
                </ul>
              </section>
              <p>{t("privacy.purge.consequence")}</p>
              <p className="font-bold">{t("privacy.purge.irreversible")}</p>
            </div>

            <label htmlFor="purge-agree" className="mt-5 flex min-h-11 items-start gap-3 rounded-md border-2 border-transparent bg-sunken p-4 transition-interactive hover:border-primary hover:bg-primary-soft">
              <Checkbox
                ref={checkbox}
                id="purge-agree"
                checked={agreed}
                disabled={working}
                aria-describedby={missing && !agreed ? "purge-error" : undefined}
                aria-invalid={missing && !agreed ? true : undefined}
                onCheckedChange={(value) => {
                  setAgreed(value === true);
                  if (value === true) setMissing(false);
                }}
              />
              <span>{t("privacy.purge.checkbox")}</span>
            </label>
            <Reveal show={missing && !agreed}>
              <p id="purge-error" role="alert" className="mt-2 font-semibold text-danger-ink">
                {t("privacy.purge.mustTick")}
              </p>
            </Reveal>
            <Reveal show={status === "error"}>
              <p role="alert" className="mt-3 font-semibold text-danger-ink">
                {errorMessage || t("errors.generic")}
              </p>
            </Reveal>

            <div className="mt-6 flex flex-col-reverse gap-3 sm:flex-row sm:justify-end">
              <Button variant="danger" onClick={submit} disabled={working}>
                {working && <Spinner className="size-5" />}
                {working ? t("privacy.purge.working") : t("privacy.purge.confirm")}
              </Button>
              <Button variant="primary" size="lg" onClick={close} disabled={working}>
                {t("privacy.purge.cancel")}
              </Button>
            </div>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
