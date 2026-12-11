import { FolderOpen, House, Settings as SettingsIcon, Sun } from "lucide-react";
import { useTranslation } from "react-i18next";

import { LanguageSwitch } from "./language-switch";
import { Button } from "./ui/button";

interface AppHeaderProps {
  projectName?: string;
  /** Leaves the open project and goes back to the start screen. */
  onCloseProject?: () => void;
  onOpenSettings: () => void;
  /** Shows the project's folder in the file manager. */
  onOpenFolder?: () => void;
}

/** Persistent but quiet: no color, no shadow; the content is the star. */
export function AppHeader({
  projectName,
  onCloseProject,
  onOpenSettings,
  onOpenFolder,
}: AppHeaderProps) {
  const { t } = useTranslation();
  return (
    <header className="border-b border-border">
      <div className="mx-auto flex min-h-16 max-w-3xl items-center gap-3 px-4 py-2">
        <div className="flex shrink-0 items-center gap-2 font-bold">
          <span
            className="grid size-8 place-content-center rounded-full bg-glow text-[#26211b]"
            aria-hidden
          >
            <Sun className="size-5" />
          </span>
          <span className="hidden sm:inline">Lumen</span>
        </div>

        {projectName ? (
          <p
            className="min-w-0 flex-1 truncate border-l border-border pl-3"
            title={projectName}
          >
            <span className="sr-only">{t("topBar.projectLabel")}: </span>
            <span className="font-semibold">{projectName}</span>
          </p>
        ) : (
          <div className="flex-1" />
        )}

        <div className="flex items-center gap-1">
          {!projectName && <LanguageSwitch />}
          {onOpenFolder && (
            <Button
              variant="ghost"
              onClick={onOpenFolder}
              title={t("topBar.openFolderTitle")}
              aria-label={t("topBar.openFolderTitle")}
            >
              <FolderOpen aria-hidden />
              <span className="hidden sm:inline">{t("topBar.openFolder")}</span>
              <span className="sr-only sm:hidden">
                {t("topBar.openFolder")}
              </span>
            </Button>
          )}
          {onCloseProject && (
            <Button variant="ghost" onClick={onCloseProject}>
              <House aria-hidden />
              <span>{t("topBar.close")}</span>
            </Button>
          )}
          <Button variant="ghost" onClick={onOpenSettings}>
            <SettingsIcon aria-hidden />
            <span className="hidden sm:inline">{t("topBar.settings")}</span>
            <span className="sr-only sm:hidden">{t("topBar.settings")}</span>
          </Button>
        </div>
      </div>
    </header>
  );
}
