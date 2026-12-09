import { beforeEach, describe, expect, it, vi } from "vitest";

const projectSummary = vi.fn();
const startProcessing = vi.fn();

vi.mock("../bindings", () => ({
  commands: { projectSummary, startProcessing },
  events: {},
}));

const { api, ApiError } = await import("./index");

describe("api wrapper", () => {
  beforeEach(() => {
    projectSummary.mockReset();
    startProcessing.mockReset();
  });

  it("resolves with the data of a successful command", async () => {
    const summary = { name: "Camp", dir: "C:/Camp.lumen" };
    projectSummary.mockResolvedValue({ status: "ok", data: summary });
    await expect(api.projectSummary()).resolves.toEqual(summary);
  });

  it("rejects with an ApiError carrying the stable code and the plain message", async () => {
    projectSummary.mockResolvedValue({
      status: "error",
      error: { code: "no_project", message: "Open or create a project first." },
    });
    const failure = await api.projectSummary().catch((e: unknown) => e);
    expect(failure).toBeInstanceOf(ApiError);
    expect(failure).toMatchObject({
      code: "no_project",
      message: "Open or create a project first.",
    });
  });

  it("starts processing with default engine options unless told otherwise", async () => {
    startProcessing.mockResolvedValue({ status: "ok", data: null });
    await api.startProcessing();
    expect(startProcessing).toHaveBeenCalledWith(null);
    await api.startProcessing({ ep: "cpu", recognizer: null });
    expect(startProcessing).toHaveBeenLastCalledWith({ ep: "cpu", recognizer: null });
  });
});
