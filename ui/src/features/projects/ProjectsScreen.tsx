import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { api, pickFolder, type RecentProject } from "../../api";
import { toUserError, type UserError } from "../../lib/errors";
import { setOpenProject, useRecentProjects } from "../../state/queries";
import { ConsentDialog } from "./ConsentDialog";
import { ProjectsView } from "./ProjectsView";

export function ProjectsScreen() {
  const { t } = useTranslation();
  const client = useQueryClient();
  const recent = useRecentProjects();
  const [consentOpen, setConsentOpen] = useState(false);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<UserError | null>(null);
  const [retry, setRetry] = useState<(() => void) | undefined>(undefined);

  async function run(action: () => Promise<Awaited<ReturnType<typeof api.openProject>>>, again: () => void) {
    setError(null);
    setRetry(undefined);
    setWorking(true);
    try {
      setOpenProject(client, await action());
    } catch (e) {
      setError(toUserError(e));
      setRetry(() => again);
    } finally {
      setWorking(false);
    }
  }

  async function createInFolder() {
    const folder = await pickFolder(t("projects.pickNew"));
    if (!folder) return;
    await run(() => api.createProject(folder), () => void createInFolder());
  }

  async function openFromFolder() {
    const folder = await pickFolder(t("projects.pickOpen"));
    if (!folder) return;
    await run(() => api.openProject(folder), () => void openFromFolder());
  }

  return (
    <>
      <ProjectsView
        recent={recent.data}
        working={working}
        error={error}
        onRetry={retry}
        onDismissError={() => setError(null)}
        onNew={() => setConsentOpen(true)}
        onOpen={() => void openFromFolder()}
        onOpenRecent={(project: RecentProject) =>
          void run(() => api.openProject(project.dir), () => void openFromFolder())
        }
      />
      <ConsentDialog
        open={consentOpen}
        onCancel={() => setConsentOpen(false)}
        onConfirm={() => {
          setConsentOpen(false);
          void createInFolder();
        }}
      />
    </>
  );
}
