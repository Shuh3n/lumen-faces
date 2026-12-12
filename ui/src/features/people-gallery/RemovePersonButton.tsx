import { UserMinus } from "lucide-react";
import { useTranslation } from "react-i18next";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "../../components/ui/alert-dialog";
import { Button } from "../../components/ui/button";

interface RemovePersonButtonProps {
  name: string;
  disabled?: boolean;
  /** A quiet text button instead of a red one, for places where removing is rare. */
  subtle?: boolean;
  onConfirm: () => void;
}

/** "Remove this person": explains what goes and what stays, and that it cannot be undone. */
export function RemovePersonButton({ name, disabled, subtle, onConfirm }: RemovePersonButtonProps) {
  const { t } = useTranslation();
  return (
    <AlertDialog>
      <AlertDialogTrigger asChild>
        <Button variant={subtle ? "ghost" : "danger"} disabled={disabled} className={subtle ? "text-danger hover:bg-danger-soft hover:text-danger-ink" : undefined}>
          <UserMinus aria-hidden />
          {t("peopleGallery.remove.open", { name })}
        </Button>
      </AlertDialogTrigger>
      <AlertDialogContent>
        <AlertDialogTitle>{t("peopleGallery.remove.title", { name })}</AlertDialogTitle>
        <AlertDialogDescription asChild>
          <div className="space-y-3">
            <p>{t("peopleGallery.remove.deleted", { name })}</p>
            <p>{t("peopleGallery.remove.kept")}</p>
            <p className="font-bold text-ink">{t("peopleGallery.remove.irreversible")}</p>
          </div>
        </AlertDialogDescription>
        <AlertDialogFooter>
          <AlertDialogAction onClick={onConfirm}>{t("peopleGallery.remove.confirm")}</AlertDialogAction>
          <AlertDialogCancel>{t("peopleGallery.remove.cancel")}</AlertDialogCancel>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
