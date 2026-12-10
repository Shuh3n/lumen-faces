import { ArrowRight, Clock, FolderOpen, FolderPlus, FolderX } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { RecentProject } from "../../api";
import { ErrorBanner } from "../../components/error-banner";
import { AnimatedList, Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Spinner } from "../../components/ui/spinner";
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
  // The project they most likely want: the latest one, when it is still there.
  const latest = recent?.[0]?.exists ? recent[0] : undefined;
  const others = latest ? (recent ?? []).slice(1) : recent;

  return (
    <div className="space-y-10">
      <div className="space-y-3">
        <h1 className="text-3xl font-bold">{t("projects.title")}</h1>
        <p className="max-w-prose text-lg text-muted">{t("projects.subtitle")}</p>
      </div>

      <Reveal show={Boolean(error)}>
        {error && (
          <ErrorBanner
            error={error}
            actionLabel={props.onRetry && error.code !== "busy" ? t("errors.chooseAnotherFolder") : undefined}
            onAction={props.onRetry}
            onDismiss={props.onDismissError}
          />
        )}
      </Reveal>

      <Reveal show={Boolean(latest)}>
        {latest && (
        <button
          type="button"
          disabled={working}
          onClick={() => props.onOpenRecent(latest)}
          className="flex min-h-28 w-full items-center gap-5 rounded-lg bg-primary px-6 py-5 text-left text-on-primary shadow-card transition-interactive press lift hover:bg-primary-hover hover:shadow-[0_10px_24px_-8px_color-mix(in_srgb,var(--primary)_55%,transparent)] disabled:cursor-not-allowed disabled:bg-disabled-bg disabled:text-disabled-ink disabled:shadow-none"
        >
          <span className="min-w-0 flex-1">
            <span className="block truncate text-2xl font-bold">{t("projects.continue", { name: latest.name })}</span>
            <span className="block text-lg">{t("projects.continueHint")}</span>
            <span className="mt-1 block truncate text-base" title={latest.dir}>
              {latest.dir} · {dateFormat.format(new Date(latest.lastOpened * 1000))}
            </span>
          </span>
          <ArrowRight className="size-8 shrink-0" aria-hidden />
        </button>
        )}
      </Reveal>

      <div className="grid gap-4 sm:grid-cols-2">
        <div className="space-y-2">
          <Button
            size="lg"
            variant={latest ? "secondary" : "primary"}
            className={latest ? "w-full border-primary text-primary" : "w-full"}
            onClick={props.onNew}
            disabled={working}
          >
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

      <Reveal show={working}>
        <p className="flex items-center justify-center gap-2 font-semibold" role="status">
          <Spinner className="size-5" />
          {t("projects.working")}
        </p>
      </Reveal>

      {(others === undefined || others.length > 0 || !latest) && (
      <section aria-labelledby="recent-title" className="space-y-3">
        <h2 id="recent-title" className="text-xl font-bold">
          {latest ? t("projects.recentOthersTitle") : t("projects.recentTitle")}
        </h2>
        <Reveal show={others?.length === 0}>
          <p className="rounded-md border border-dashed border-border-strong p-5 text-muted">
            {t("projects.recentEmpty")}
          </p>
        </Reveal>
        <AnimatedList
          items={others ?? []}
          keyOf={(project) => project.dir}
          gap="0.5rem"
          renderItem={(project) => (
            <button
              type="button"
              disabled={!project.exists || working}
              onClick={() => props.onOpenRecent(project)}
              aria-label={t("projects.recentOpenLabel", { name: project.name })}
              className={cn(
                "flex min-h-16 w-full items-center gap-4 rounded-md border px-4 py-3 text-left transition-interactive",
                project.exists
                  ? "press lift border-border bg-surface shadow-card hover:border-primary hover:bg-primary-soft hover:shadow-[0_6px_16px_-6px_color-mix(in_srgb,var(--primary)_40%,transparent)]"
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
          )}
        />
      </section>
      )}
    </div>
  );
}
