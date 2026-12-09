import { useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";

import { api, events } from "../api";
import { runMatch } from "../features/results/run-match";
import { type JobEvent, useJobStore } from "./job-store";
import { refreshSummary } from "./queries";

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
      events.engineReady.listen((e) => forward({ type: "engine-ready", payload: e.payload })),
      events.engineFallback.listen((e) => forward({ type: "engine-fallback", payload: e.payload })),
      events.jobError.listen((e) => forward({ type: "job-error", payload: e.payload }, true)),
    ];

    const unlisteners: Array<() => void> = [];
    void Promise.all(subscriptions).then((fns) => {
      if (disposed) fns.forEach((fn) => fn());
      else unlisteners.push(...fns);
    });

    // A reload during a run: ask what is happening instead of assuming nothing is.
    void Promise.all([api.runState(), api.currentJob(), api.engineStatus()]).then(
      ([runState, job, engine]) => {
        if (!disposed) dispatch({ type: "hydrate", runState, job, engine });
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
