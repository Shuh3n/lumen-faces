import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { AppHeader } from "./components/app-header";
import { ErrorBanner } from "./components/error-banner";
import { PeopleGalleryScreen } from "./features/people-gallery/PeopleGalleryScreen";
import { ProjectHome } from "./features/project/ProjectHome";
import { ProjectsScreen } from "./features/projects/ProjectsScreen";
import { ReviewScreen } from "./features/review/ReviewScreen";
import { SettingsDialog } from "./features/settings/SettingsDialog";
import { toUserError } from "./lib/errors";
import { useProjectSummary } from "./state/queries";
import { useBackendEvents } from "./state/use-backend-events";

export function App() {
  const { t } = useTranslation();
  const [settingsOpen, setSettingsOpen] = useState(false);
  const summary = useProjectSummary();
  useBackendEvents();
  // The full-screen views are part of step 3; closing the project always goes back home.
  const [view, setView] = useState<"home" | "review" | "people">("home");
  const projectOpen = Boolean(summary.data);
  useEffect(() => {
    if (!projectOpen) setView("home");
  }, [projectOpen]);

  let screen;
  if (summary.isPending) {
    screen = (
      <main className="grid min-h-[60vh] place-content-center">
        <p className="text-lg text-muted" role="status">
          {t("boot.loading")}
        </p>
      </main>
    );
  } else if (summary.data && view === "review") {
    screen = <ReviewScreen onLeave={() => setView("home")} onSeePeople={() => setView("people")} />;
  } else if (summary.data && view === "people") {
    screen = <PeopleGalleryScreen onLeave={() => setView("home")} />;
  } else if (summary.data) {
    screen = (
      <ProjectHome
        summary={summary.data}
        onOpenSettings={() => setSettingsOpen(true)}
        onOpenReview={() => setView("review")}
        onOpenPeople={() => setView("people")}
      />
    );
  } else {
    screen = (
      <>
        <AppHeader onOpenSettings={() => setSettingsOpen(true)} />
        <main className="mx-auto max-w-3xl space-y-6 px-4 py-10">
          {summary.isError && (
            <ErrorBanner error={toUserError(summary.error)} actionLabel={t("common.retry")} onAction={() => void summary.refetch()} />
          )}
          <ProjectsScreen />
        </main>
      </>
    );
  }

  return (
    <>
      {screen}
      <SettingsDialog open={settingsOpen} onOpenChange={setSettingsOpen} />
    </>
  );
}
