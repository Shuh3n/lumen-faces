import { CheckCircle2, FolderOpen, PauseCircle, Play, RotateCw, Share2 } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { ExportFinished } from "../../api";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { useFocusOnMount } from "../../lib/use-focus";
import { folderName, outcomeOf, summarizeFailures } from "./share-logic";

export interface ShareResultProps {
  result: ExportFinished;
  onOpenFolder: () => void;
  /** Make what is left (stopped) or what failed (with problems). */
  onContinue: () => void;
  onRetry: () => void;
  /** Back to the choices. */
  onNewExport: () => void;
}

/** How the export ended. Calm: say what happened, what is where, and the one next thing. */
export function ShareResult({ result, onOpenFolder, onContinue, onRetry, onNewExport }: ShareResultProps) {
  const { t } = useTranslation();
  const heading = useFocusOnMount<HTMLHeadingElement>();
  const outcome = outcomeOf(result);
  const failures = summarizeFailures(result);
  const folder = folderName(result.outDir);

  const title = {
    complete: t("share.done.title"),
    withProblems: t("share.done.titleProblems"),
    stopped: t("share.stopped.title"),
    nothing: t("share.nothing.title"),
  }[outcome];

  return (
    <div className="space-y-6">
      <div className="space-y-3">
        <h3 ref={heading} tabIndex={-1} className="flex items-center gap-2 text-lg font-bold">
          {outcome === "stopped" ? (
            <PauseCircle className="size-7 shrink-0 text-primary" aria-hidden />
          ) : (
            <CheckCircle2 className="size-7 shrink-0 text-success" aria-hidden />
          )}
          {title}
        </h3>
        {outcome === "nothing" ? (
          <p>{t("share.nothing.body")}</p>
        ) : outcome === "stopped" ? (
          <p>
            {t("share.stopped.body", { count: result.counts.done })} {t("share.stopped.left", { count: result.counts.pending })}
          </p>
        ) : (
          <p>
            {t("share.done.body", { count: result.counts.done })}{" "}
            <span title={result.outDir} className="font-semibold">
              {t("share.done.where", { folder })}
            </span>
          </p>
        )}
      </div>

      {outcome === "withProblems" && (
        <Callout tone="warn" title={t("share.failures.title", { count: result.counts.failed })}>
          <ul className="mt-1 list-disc space-y-1 pl-5">
            {failures.groups.map((group) => (
              <li key={`${group.personName}-${group.kind}-${group.reason}`}>
                <span className="font-semibold">
                  {t("share.failures.item", {
                    name: group.personName,
                    what: t(`share.failures.kind.${group.kind}`, { count: group.count }),
                  })}
                </span>{" "}
                {t(`share.failures.reason.${group.reason}`)}
              </li>
            ))}
            {failures.hidden > 0 && <li>{t("share.failures.more", { count: failures.hidden })}</li>}
          </ul>
          <ul className="mt-3 space-y-1">
            {failures.reasons.map((reason) => (
              <li key={reason}>{t(`share.failures.hint.${reason}`)}</li>
            ))}
          </ul>
        </Callout>
      )}

      {outcome === "complete" && <p className="text-muted">{t("share.done.tip")}</p>}

      <div className="flex flex-wrap items-center gap-3">
        {outcome === "stopped" ? (
          <Button variant="primary" size="lg" onClick={onContinue}>
            <Play aria-hidden />
            {t("share.continue")}
          </Button>
        ) : outcome !== "nothing" ? (
          <Button variant="primary" size="lg" onClick={onOpenFolder}>
            <FolderOpen aria-hidden />
            {t("share.openFolder")}
          </Button>
        ) : null}
        {outcome === "stopped" && (
          <Button onClick={onOpenFolder}>
            <FolderOpen aria-hidden />
            {t("share.openFolder")}
          </Button>
        )}
        {outcome === "withProblems" && (
          <Button onClick={onRetry}>
            <RotateCw aria-hidden />
            {t("share.failures.retry")}
          </Button>
        )}
        <Button variant={outcome === "nothing" ? "primary" : "ghost"} onClick={onNewExport}>
          <Share2 aria-hidden />
          {outcome === "stopped" ? t("share.stopped.change") : t("share.again")}
        </Button>
      </div>
    </div>
  );
}
