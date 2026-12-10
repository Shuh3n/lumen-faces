import type { QueryClient } from "@tanstack/react-query";

import { api, ApiError } from "../../api";
import { toUserError, type UserError } from "../../lib/errors";
import { useJobStore } from "../../state/job-store";
import { queryKeys, refreshSummary } from "../../state/queries";

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export type NameOutcome = { ok: true } | { ok: false; error: UserError };

/**
 * Gives a name to an unnamed person: the backend enrolls their faces and sorts every photo
 * again, so the lists of people, photos to check and what would be shared are all out of date
 * afterwards. Right after a processing run the job slot may still be closing, so a `busy`
 * answer is retried a few times instead of being shown to the person.
 */
export async function nameUnnamed(
  client: QueryClient,
  key: number,
  name: string,
  retryDelayMs = 800,
): Promise<NameOutcome> {
  const { dispatch } = useJobStore.getState();
  dispatch({ type: "job-started", job: "match" });
  let outcome: NameOutcome = { ok: true };
  try {
    for (let attempt = 0; ; attempt++) {
      try {
        await api.nameUnnamedPerson(key, name);
        break;
      } catch (error) {
        const busy = error instanceof ApiError && error.code === "busy";
        if (!busy || attempt >= 4) throw error;
        await sleep(retryDelayMs);
      }
    }
  } catch (error) {
    outcome = { ok: false, error: toUserError(error) };
  } finally {
    dispatch({ type: "job-ended", job: "match" });
  }
  // Whether it worked or the group was already gone, what is on screen may be out of date.
  void client.invalidateQueries({ queryKey: queryKeys.people });
  void client.invalidateQueries({ queryKey: queryKeys.review });
  void client.invalidateQueries({ queryKey: ["export-preview"] });
  void client.invalidateQueries({ queryKey: ["unnamed-people"] });
  await refreshSummary(client);
  return outcome;
}
