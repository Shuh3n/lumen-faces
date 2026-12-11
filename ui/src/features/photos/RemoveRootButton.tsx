import { FolderMinus } from "lucide-react";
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

interface RemoveRootButtonProps {
  label: string;
  disabled?: boolean;
  onConfirm: () => void;
}

/** "Stop using this folder": explains that only Lumen's record goes, never the photos. */
export function RemoveRootButton({ label, disabled, onConfirm }: RemoveRootButtonProps) {
  const { t } = useTranslation();
  return (
    <AlertDialog>
      <AlertDialogTrigger asChild>
        <Button variant="secondary" disabled={disabled} aria-label={t("photos.remove.open", { name: label })}>
          <FolderMinus aria-hidden />
          {t("photos.remove.short")}
        </Button>
      </AlertDialogTrigger>
      <AlertDialogContent>
        <AlertDialogTitle>{t("photos.remove.title", { name: label })}</AlertDialogTitle>
        <AlertDialogDescription asChild>
          <div className="space-y-3">
            <p>{t("photos.remove.forgets")}</p>
            <p>{t("photos.remove.kept")}</p>
          </div>
        </AlertDialogDescription>
        <AlertDialogFooter>
          <AlertDialogAction onClick={onConfirm}>{t("photos.remove.confirm")}</AlertDialogAction>
          <AlertDialogCancel>{t("photos.remove.cancel")}</AlertDialogCancel>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
