import { Clock, FolderOpen, FolderPlus, FolderX, Loader2 } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { RecentProject } from "../../api";
import { ErrorBanner } from "../../components/error-banner";
import { Button } from "../../components/ui/button";
import type { UserError } from "../../lib/errors";
import { cn } from "../../lib/utils";

export interface ProjectsViewProps {
  /** `undefined` while the list is loading, so "no projects yet" is not flashed. */
  recent: RecentProject[] | undefined;
  working: boolean;
  error: UserError | null;
  /** Repeats the last attempt, when that makes sense. */
  onRetry?: () => void;
  onDismissError: () => void;
  onNew: () => void;
  onOpen: () => void;
  onOpenRecent: (project: RecentProject) => void;
}

export function ProjectsView(props: ProjectsViewProps) {
  const { t, i18n } = useTranslation();
  const { recent, working, error } = props;
  const dateFormat = new Intl.DateTimeFormat(i18n.language, { dateStyle: "medium" });

  return (
    <div className="space-y-10">
      <div className="space-y-3">
        <h1 className="text-3xl font-bold">{t("projects.title")}</h1>
        <p className="max-w-prose text-lg text-muted">{t("projects.subtitle")}</p>
      </div>

      {error && (
        <ErrorBanner
          error={error}
          actionLabel={props.onRetry && error.code !== "busy" ? t("errors.chooseAnotherFolder") : undefined}
          onAction={props.onRetry}
          onDismiss={props.onDismissError}
        />
      )}

      <div className="grid gap-4 sm:grid-cols-2">
        <div className="space-y-2">
          <Button size="lg" variant="primary" className="w-full" onClick={props.onNew} disabled={working}>
            <FolderPlus aria-hidden />
            {t("projects.new")}
          </Button>
          <p className="text-center text-muted">{t("projects.newHint")}</p>
        </div>
        <div className="space-y-2">
          <Button size="lg" variant="secondary" className="w-full" onClick={props.onOpen} disabled={working}>
            <FolderOpen aria-hidden />
            {t("projects.open")}
          </Button>
          <p className="text-center text-muted">{t("projects.openHint")}</p>
        </div>
      </div>

      {working && (
        <p className="flex items-center justify-center gap-2 font-semibold" role="status">
          <Loader2 className="size-5 animate-spin" aria-hidden />
          {t("projects.working")}
        </p>
      )}

      <section aria-labelledby="recent-title" className="space-y-3">
        <h2 id="recent-title" className="text-xl font-bold">
          {t("projects.recentTitle")}
        </h2>
        {recent === undefined ? null : recent.length === 0 ? (
          <p className="rounded-md border border-dashed border-border-strong p-5 text-muted">
            {t("projects.recentEmpty")}
          </p>
        ) : (
          <ul className="space-y-2">
            {recent.map((project) => (
              <li key={project.dir}>
                <button
                  type="button"
                  disabled={!project.exists || working}
                  onClick={() => props.onOpenRecent(project)}
                  aria-label={t("projects.recentOpenLabel", { name: project.name })}
                  className={cn(
                    "flex min-h-16 w-full items-center gap-4 rounded-md border px-4 py-3 text-left transition-colors duration-200",
                    project.exists
                      ? "border-border bg-surface shadow-card hover:border-primary hover:bg-primary-soft"
                      : "cursor-not-allowed border-dashed border-border-strong bg-sunken text-muted",
                  )}
                >
                  {project.exists ? (
                    <FolderOpen className="size-6 shrink-0 text-primary" aria-hidden />
                  ) : (
                    <FolderX className="size-6 shrink-0" aria-hidden />
                  )}
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-semibold">{project.name}</span>
                    <span className="block truncate text-muted" title={project.dir}>
                      {project.exists ? project.dir : t("projects.recentMissing")}
                    </span>
                  </span>
                  {project.exists && (
                    <span className="hidden shrink-0 items-center gap-1.5 text-muted sm:inline-flex">
                      <Clock className="size-4" aria-hidden />
                      {dateFormat.format(new Date(project.lastOpened * 1000))}
                    </span>
                  )}
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
