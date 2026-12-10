import { lazy, Suspense, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { AppHeader } from "./components/app-header";
import { ErrorBanner } from "./components/error-banner";
import { Reveal } from "./components/motion";
import { ScreenLoading } from "./components/screen-loading";
import { ProjectHome } from "./features/project/ProjectHome";
import { ProjectsScreen } from "./features/projects/ProjectsScreen";
import { UpdatePrompts } from "./features/updates/UpdatePrompts";
import { toUserError } from "./lib/errors";
import { useProjectSummary } from "./state/queries";
import { useBackendEvents } from "./state/use-backend-events";

// Screens that are not the first thing seen load on demand, keeping the first paint small.
const ReviewScreen = lazy(() => import("./features/review/ReviewScreen").then((m) => ({ default: m.ReviewScreen })));
const PeopleGalleryScreen = lazy(() =>
  import("./features/people-gallery/PeopleGalleryScreen").then((m) => ({ default: m.PeopleGalleryScreen })),
);
const SettingsDialog = lazy(() =>
  import("./features/settings/SettingsDialog").then((m) => ({ default: m.SettingsDialog })),
);

export function App() {
  const { t } = useTranslation();
  const [settingsOpen, setSettingsOpen] = useState(false);
  // Mounted on first use and kept, so closing it still animates.
  const [settingsLoaded, setSettingsLoaded] = useState(false);
  const openSettings = () => {
    setSettingsLoaded(true);
    setSettingsOpen(true);
  };
  const summary = useProjectSummary();
  useBackendEvents();
  // The full-screen views are part of step 3; closing the project always goes back home.
  const [view, setView] = useState<"home" | "review" | "people">("home");
  const projectOpen = Boolean(summary.data);
  useEffect(() => {
    if (!projectOpen) setView("home");
  }, [projectOpen]);

  let screen;
  let screenKey: string;
  if (summary.isPending) {
    screenKey = "boot";
    screen = (
      <main className="grid min-h-[60vh] place-content-center">
        <p className="text-lg text-muted" role="status">
          {t("boot.loading")}
        </p>
      </main>
    );
  } else if (summary.data && view === "review") {
    screenKey = "review";
    screen = <ReviewScreen onLeave={() => setView("home")} onSeePeople={() => setView("people")} />;
  } else if (summary.data && view === "people") {
    screenKey = "people";
    screen = <PeopleGalleryScreen onLeave={() => setView("home")} />;
  } else if (summary.data) {
    screenKey = "home";
    screen = (
      <ProjectHome
        summary={summary.data}
        onOpenSettings={openSettings}
        onOpenReview={() => setView("review")}
        onOpenPeople={() => setView("people")}
      />
    );
  } else {
    screenKey = "projects";
    screen = (
      <>
        <AppHeader onOpenSettings={openSettings} />
        <main className="mx-auto max-w-3xl space-y-6 px-4 py-10">
          <Reveal show={summary.isError}>
            <ErrorBanner error={toUserError(summary.error)} actionLabel={t("common.retry")} onAction={() => void summary.refetch()} />
          </Reveal>
          <ProjectsScreen />
        </main>
      </>
    );
  }

  return (
    <>
      <UpdatePrompts />
      <Suspense fallback={<ScreenLoading />}>
        {/* A new screen fades in; the keyed wrapper restarts the animation on every change. */}
        <div key={screenKey} className="animate-fade">
          {screen}
        </div>
      </Suspense>
      {settingsLoaded && (
        <Suspense fallback={null}>
          <SettingsDialog open={settingsOpen} onOpenChange={setSettingsOpen} />
        </Suspense>
      )}
    </>
  );
}
