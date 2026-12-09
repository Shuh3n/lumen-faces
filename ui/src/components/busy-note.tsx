import { useTranslation } from "react-i18next";

import type { JobKind } from "../api";

/** Says what Lumen is doing right now, instead of a bare "busy". */
export function BusyNote({ job }: { job?: JobKind | null }) {
  const { t } = useTranslation();
  return <p className="text-muted">{job ? t("errors.busyJob", { job: t(`job.${job}`) }) : t("errors.busy")}</p>;
}
