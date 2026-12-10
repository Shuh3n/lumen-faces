import { type QueryClient, useQuery } from "@tanstack/react-query";

import { api, ApiError, type ProjectSummary } from "../api";

export const queryKeys = {
  summary: ["project-summary"] as const,
  recent: ["recent-projects"] as const,
  review: ["review"] as const,
  people: ["people"] as const,
  unnamed: (decisions: unknown) => ["unnamed-people", decisions] as const,
  gallery: (personId: number) => ["gallery", personId] as const,
  calibration: ["calibration"] as const,
  lastExport: ["last-export"] as const,
  exportPreview: (options: unknown) => ["export-preview", options] as const,
};

/** `null` means "no project is open". Any other failure is a real error. */
async function fetchSummary(): Promise<ProjectSummary | null> {
  try {
    return await api.projectSummary();
  } catch (error) {
    if (error instanceof ApiError && error.code === "no_project") return null;
    throw error;
  }
}

export function useProjectSummary() {
  return useQuery({ queryKey: queryKeys.summary, queryFn: fetchSummary, retry: false, staleTime: Infinity });
}

export function useRecentProjects() {
  return useQuery({ queryKey: queryKeys.recent, queryFn: api.recentProjects, retry: false });
}

/** What the project remembers of its last export (for the share step and its card). */
export function useLastExport() {
  return useQuery({ queryKey: queryKeys.lastExport, queryFn: api.lastExport, retry: false });
}

export function setOpenProject(client: QueryClient, summary: ProjectSummary | null): void {
  client.setQueryData(queryKeys.summary, summary);
  // Another project (or none) has another last export.
  client.removeQueries({ queryKey: queryKeys.lastExport });
  void client.invalidateQueries({ queryKey: queryKeys.recent });
}

export function refreshSummary(client: QueryClient): Promise<void> {
  return client.invalidateQueries({ queryKey: queryKeys.summary });
}
