import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "../../api";
import { initialJobState, useJobStore } from "../../state/job-store";

const { runMatchCommand } = vi.hoisted(() => ({ runMatchCommand: vi.fn() }));
vi.mock("../../api", async (importOriginal) => {
  const original = await importOriginal<typeof import("../../api")>();
  return { ...original, api: { ...original.api, runMatch: runMatchCommand } };
});

const { runMatch } = await import("./run-match");

describe("runMatch", () => {
  beforeEach(() => {
    runMatchCommand.mockReset();
    useJobStore.setState({ ...initialJobState });
  });

  it("frees the job slot and refreshes the summary on success", async () => {
    runMatchCommand.mockResolvedValue({ auto: 1, review: 2, unknown: 3 });
    const client = new QueryClient();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    await runMatch(client, 0);
    expect(useJobStore.getState().activeJob).toBeNull();
    expect(useJobStore.getState().error).toBeNull();
    expect(invalidate).toHaveBeenCalled();
  });

  it("quietly retries while the previous job is still closing", async () => {
    runMatchCommand
      .mockRejectedValueOnce(new ApiError({ code: "busy", message: "busy" }))
      .mockResolvedValue({ auto: 0, review: 0, unknown: 0 });
    await runMatch(new QueryClient(), 0);
    expect(runMatchCommand).toHaveBeenCalledTimes(2);
    expect(useJobStore.getState().error).toBeNull();
  });

  it("reports a real failure as a job error with the plain message", async () => {
    runMatchCommand.mockRejectedValue(new ApiError({ code: "database", message: "Could not save." }));
    await runMatch(new QueryClient(), 0);
    expect(useJobStore.getState().error).toEqual({
      job: "match",
      error: { code: "database", message: "Could not save." },
    });
    expect(useJobStore.getState().activeJob).toBeNull();
  });

  it("gives up after a few busy answers", async () => {
    runMatchCommand.mockRejectedValue(new ApiError({ code: "busy", message: "busy" }));
    await runMatch(new QueryClient(), 0);
    expect(runMatchCommand).toHaveBeenCalledTimes(5);
    expect(useJobStore.getState().error?.error.code).toBe("busy");
  });
});
