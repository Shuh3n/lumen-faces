import { useTranslation } from "react-i18next";

import { Spinner } from "./ui/spinner";

/** Shown while a screen's code loads from disk; usually too quick to notice. */
export function ScreenLoading({ compact = false }: { compact?: boolean }) {
  const { t } = useTranslation();
  return (
    <div className={compact ? "animate-fade py-6" : "animate-fade grid min-h-[60vh] place-content-center"}>
      <p className="flex items-center gap-2 text-lg text-muted" role="status">
        <Spinner className="size-5" />
        {t("common.loading")}
      </p>
    </div>
  );
}
