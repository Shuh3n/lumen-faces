import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "../api";

export const updateKeys = {
  consent: ["update-consent"] as const,
  notice: ["update-notice"] as const,
};

/** What the person answered about checking for new versions. */
export function useUpdateConsent() {
  return useQuery({ queryKey: updateKeys.consent, queryFn: () => api.updateConsent(), retry: false, staleTime: Infinity });
}

/** Saves a yes or a no; the saved answer is what the UI shows afterwards. */
export function useSaveUpdateConsent() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (enabled: boolean) => api.setUpdateConsent(enabled),
    onSuccess: (_data, enabled) => client.setQueryData(updateKeys.consent, enabled ? "enabled" : "disabled"),
  });
}

/**
 * The newer version, looked up once per session and only after a yes. Any failure is silent:
 * there is simply nothing to show.
 */
export function useUpdateNotice() {
  const consent = useUpdateConsent();
  const enabled = consent.data === "enabled";
  const notice = useQuery({
    queryKey: updateKeys.notice,
    queryFn: () => api.checkForUpdate(),
    enabled,
    retry: false,
    staleTime: Infinity,
    refetchOnWindowFocus: false,
  });
  return enabled ? (notice.data ?? null) : null;
}
