import { useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";

import { api, events } from "../api";
import { runMatch } from "../features/results/run-match";
import { type JobEvent, useJobStore } from "./job-store";
import { queryKeys, refreshSummary } from "./queries";

/**
 * Connects backend events to the job store for the whole app lifetime, and restores the live
 * job after a WebView reload. Every job reports failure through `job-error`, so it is always
 * listened to.
 */
export function useBackendEvents(): void {
  const client = useQueryClient();

  useEffect(() => {
    const { dispatch } = useJobStore.getState();
    let disposed = false;

    const forward = (event: JobEvent, refresh = false) => {
      dispatch(event);
      if (refresh) void refreshSummary(client);
    };

    const subscriptions = [
      events.scanProgress.listen((e) => forward({ type: "scan-progress", payload: e.payload })),
      events.scanFinished.listen((e) => forward({ type: "scan-finished", payload: e.payload }, true)),
      events.enrollProgress.listen((e) => forward({ type: "enroll-progress", payload: e.payload })),
      events.enrollFinished.listen((e) => forward({ type: "enroll-finished", payload: e.payload }, true)),
      events.processProgress.listen((e) => forward({ type: "process-progress", payload: e.payload })),
      events.processState.listen((e) => forward({ type: "process-state", payload: e.payload }, true)),
      events.processFinished.listen((e) => {
        forward({ type: "process-finished", payload: e.payload }, true);
        void runMatch(client);
      }),
      events.exportProgress.listen((e) => forward({ type: "export-progress", payload: e.payload })),
      events.exportState.listen((e) => forward({ type: "export-state", payload: e.payload })),
      events.exportFinished.listen((e) => {
        forward({ type: "export-finished", payload: e.payload });
        // What is left to continue, and where the last export went, changed.
        void client.invalidateQueries({ queryKey: queryKeys.lastExport });
      }),
      events.engineReady.listen((e) => forward({ type: "engine-ready", payload: e.payload })),
      events.engineFallback.listen((e) => forward({ type: "engine-fallback", payload: e.payload })),
      events.rootUnavailable.listen((e) => forward({ type: "root-unavailable", payload: e.payload })),
      events.backupWarning.listen((e) => forward({ type: "backup-warning", payload: e.payload })),
      events.jobError.listen((e) => forward({ type: "job-error", payload: e.payload }, true)),
    ];

    const unlisteners: Array<() => void> = [];
    void Promise.all(subscriptions).then((fns) => {
      if (disposed) fns.forEach((fn) => fn());
      else unlisteners.push(...fns);
    });

    // A reload during a run: ask what is happening instead of assuming nothing is.
    void Promise.all([api.runState(), api.currentJob(), api.engineStatus(), api.exportState()]).then(
      ([runState, job, engine, exportState]) => {
        if (!disposed) dispatch({ type: "hydrate", runState, job, engine, exportState });
      },
      () => {
        // Nothing to restore (no project yet): the store keeps its idle defaults.
      },
    );

    return () => {
      disposed = true;
      unlisteners.forEach((fn) => fn());
    };
  }, [client]);
}
