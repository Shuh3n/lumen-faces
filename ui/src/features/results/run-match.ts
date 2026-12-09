import type { QueryClient } from "@tanstack/react-query";

import { api, ApiError } from "../../api";
import { toUserError } from "../../lib/errors";
import { useJobStore } from "../../state/job-store";
import { refreshSummary } from "../../state/queries";

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/**
 * Re-sorts the faces. Right after a processing run the job slot may still be closing, so a
 * `busy` answer is retried a few times instead of being shown to the person.
 */
export async function runMatch(client: QueryClient, retryDelayMs = 800): Promise<void> {
  const { dispatch } = useJobStore.getState();
  dispatch({ type: "job-started", job: "match" });
  try {
    for (let attempt = 0; ; attempt++) {
      try {
        await api.runMatch();
        break;
      } catch (error) {
        const busy = error instanceof ApiError && error.code === "busy";
        if (!busy || attempt >= 4) throw error;
        await sleep(retryDelayMs);
      }
    }
    dispatch({ type: "job-ended", job: "match" });
    await refreshSummary(client);
  } catch (error) {
    dispatch({ type: "job-error", payload: { job: "match", error: toUserError(error) } });
  }
}
