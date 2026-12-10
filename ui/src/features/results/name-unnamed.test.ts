import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "../../api";
import { initialJobState, useJobStore } from "../../state/job-store";

const { nameCommand } = vi.hoisted(() => ({ nameCommand: vi.fn() }));
vi.mock("../../api", async (importOriginal) => {
  const original = await importOriginal<typeof import("../../api")>();
  return { ...original, api: { ...original.api, nameUnnamedPerson: nameCommand } };
});

const { nameUnnamed } = await import("./name-unnamed");

describe("nameUnnamed", () => {
  beforeEach(() => {
    nameCommand.mockReset();
    useJobStore.setState({ ...initialJobState });
  });

  it("names the person, frees the job slot and refreshes every list that changed", async () => {
    nameCommand.mockResolvedValue({ personId: 5, matching: { auto: 1, review: 0, unknown: 0 } });
    const client = new QueryClient();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    const outcome = await nameUnnamed(client, 11, "Ana", 0);
    expect(outcome).toEqual({ ok: true });
    expect(nameCommand).toHaveBeenCalledWith(11, "Ana");
    expect(useJobStore.getState().activeJob).toBeNull();
    const keys = invalidate.mock.calls.map((call) => (call[0]?.queryKey as unknown[])[0]);
    expect(keys).toEqual(expect.arrayContaining(["people", "review", "export-preview", "unnamed-people", "project-summary"]));
  });

  it("holds the match slot while it works", async () => {
    let during: string | null = "unset";
    nameCommand.mockImplementation(async () => {
      during = useJobStore.getState().activeJob;
      return { personId: 5, matching: { auto: 0, review: 0, unknown: 0 } };
    });
    await nameUnnamed(new QueryClient(), 11, "Ana", 0);
    expect(during).toBe("match");
  });

  it("quietly retries while the previous job is still closing", async () => {
    nameCommand
      .mockRejectedValueOnce(new ApiError({ code: "busy", message: "busy" }))
      .mockResolvedValue({ personId: 5, matching: { auto: 0, review: 0, unknown: 0 } });
    const outcome = await nameUnnamed(new QueryClient(), 11, "Ana", 0);
    expect(outcome).toEqual({ ok: true });
    expect(nameCommand).toHaveBeenCalledTimes(2);
  });

  it("hands the plain sentence back when it fails, and still frees the slot", async () => {
    nameCommand.mockRejectedValue(new ApiError({ code: "unnamed_not_found", message: "That group changed." }));
    const client = new QueryClient();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    const outcome = await nameUnnamed(client, 11, "Ana", 0);
    expect(outcome).toEqual({ ok: false, error: { code: "unnamed_not_found", message: "That group changed." } });
    expect(useJobStore.getState().activeJob).toBeNull();
    // The list is out of date when the group is gone.
    expect(invalidate).toHaveBeenCalled();
  });
});
