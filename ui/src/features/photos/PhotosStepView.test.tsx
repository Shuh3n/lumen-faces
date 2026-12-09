import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { PhotosStepView, type PhotosStepViewProps } from "./PhotosStepView";

const counts = { pending: 1770, processing: 0, done: 1230, failed: 0, missing: 0, unsupported: 0, total: 3000 };

function setup(overrides: Partial<PhotosStepViewProps> = {}) {
  const handlers = {
    onAddFolder: vi.fn(),
    onRemapRoot: vi.fn(),
    onStart: vi.fn(),
    onPause: vi.fn(),
    onResume: vi.fn(),
    onStop: vi.fn(),
    onRescan: vi.fn(),
    onRetry: vi.fn(),
    onDismissError: vi.fn(),
  };
  const props: PhotosStepViewProps = {
    roots: [{ id: 1, path: "D:\\Camp", label: "Camp", available: true }],
    counts,
    peopleCount: 5,
    busy: false,
    isScanning: false,
    scan: null,
    scanResult: null,
    runState: "idle",
    progress: null,
    engine: null,
    fellBack: false,
    processResult: null,
    error: null,
    ...handlers,
    ...overrides,
  };
  render(<PhotosStepView {...props} />);
  return handlers;
}

const running = {
  runState: "running" as const,
  progress: { processed: 1230, total: 3000, failed: 0, photosPerSecond: 7.4, etaSeconds: 240 },
};

describe("PhotosStepView while processing", () => {
  it("offers Pause (and no Resume) while running", async () => {
    const handlers = setup(running);
    expect(screen.getByRole("button", { name: "Pause" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Resume" })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Pause" }));
    expect(handlers.onPause).toHaveBeenCalledOnce();
  });

  it("offers Resume (and no Pause) while paused", async () => {
    const handlers = setup({ ...running, runState: "paused" });
    expect(screen.getByRole("button", { name: "Resume" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Pause" })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect(handlers.onResume).toHaveBeenCalledOnce();
  });

  it("disables the controls while stopping", () => {
    setup({ ...running, runState: "stopping" });
    expect(screen.getByRole("button", { name: "Stop" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Pause" })).toBeDisabled();
  });

  it("asks before stopping and explains that nothing is lost", async () => {
    const handlers = setup(running);
    await userEvent.click(screen.getByRole("button", { name: "Stop" }));
    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).getByText(/Nothing is lost/)).toBeInTheDocument();
    expect(handlers.onStop).not.toHaveBeenCalled();

    await userEvent.click(within(dialog).getByRole("button", { name: "No, keep going" }));
    expect(handlers.onStop).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("stops only after the person confirms", async () => {
    const handlers = setup(running);
    await userEvent.click(screen.getByRole("button", { name: "Stop" }));
    await userEvent.click(await screen.findByRole("button", { name: "Yes, stop" }));
    expect(handlers.onStop).toHaveBeenCalledOnce();
  });

  it("shows honest progress: time left, counts, speed, engine, and that closing is safe", () => {
    setup({ ...running, engine: "gpu" });
    expect(screen.getByText("About 4 minutes left · 1,230 of 3,000 photos")).toBeInTheDocument();
    expect(screen.getByText(/7\.4 photos per second/)).toBeInTheDocument();
    expect(screen.getByText("Using your graphics card")).toBeInTheDocument();
    expect(screen.getByText(/close the app at any time/)).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "41");
  });

  it("says Using the processor and shows a calm notice after a fallback", () => {
    setup({ ...running, engine: "cpu", fellBack: true });
    expect(screen.getByText("Using the processor")).toBeInTheDocument();
    expect(screen.getByText(/switched to the processor/).closest('[role="status"]')).not.toBeNull();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not claim a time before the engine has measured one", () => {
    setup({ runState: "running", progress: { processed: 0, total: 3000, failed: 0 } });
    expect(screen.getByText(/Calculating the time left/)).toBeInTheDocument();
  });
});

describe("PhotosStepView when idle", () => {
  it("makes 'Find people in photos' the one primary action when photos are waiting", async () => {
    const handlers = setup({ counts: { ...counts, pending: 3000, done: 0 } });
    await userEvent.click(screen.getByRole("button", { name: "Find people in photos" }));
    expect(handlers.onStart).toHaveBeenCalledOnce();
  });

  it("offers to continue after a partial run", () => {
    setup();
    expect(screen.getByRole("button", { name: "Continue finding people" })).toBeInTheDocument();
  });

  it("asks to add a folder first when the project has no photos", async () => {
    const handlers = setup({ roots: [], counts: { ...counts, pending: 0, done: 0, total: 0 } });
    expect(screen.queryByRole("button", { name: /Find people/ })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Add a photo folder" }));
    expect(handlers.onAddFolder).toHaveBeenCalledOnce();
  });

  it("shows a folder that is not connected, with a way to fix it", async () => {
    const handlers = setup({
      roots: [{ id: 7, path: "E:\\USB", label: "USB", available: false }],
    });
    expect(screen.getByText("Not connected")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Choose where it is now" }));
    expect(handlers.onRemapRoot).toHaveBeenCalledWith(7);
  });

  it("explains problem photos in plain language behind a disclosure", async () => {
    setup({
      counts: { ...counts, pending: 0, done: 2995, failed: 2, unsupported: 1, missing: 2, total: 3000 },
    });
    expect(screen.getByText("5 photos could not be used")).toBeInTheDocument();
    expect(screen.queryByText(/may be damaged/)).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "What does this mean?" }));
    expect(screen.getByText("2 photos could not be read")).toBeInTheDocument();
    expect(screen.getByText("1 photo is in a format Lumen can't open")).toBeInTheDocument();
    expect(screen.getByText("2 photos can't be found anymore")).toBeInTheDocument();
  });

  it("disables starting while another task holds the job slot", () => {
    setup({ busy: true });
    expect(screen.getByRole("button", { name: "Continue finding people" })).toBeDisabled();
  });

  it("shows an error as a sentence with a way to retry", async () => {
    const handlers = setup({ error: { code: "folder_not_found", message: "That folder can't be found." } });
    expect(screen.getByRole("alert")).toHaveTextContent("That folder can't be found.");
    expect(screen.getByRole("alert")).not.toHaveTextContent("folder_not_found");
    await userEvent.click(within(screen.getByRole("alert")).getByRole("button", { name: "Dismiss" }));
    expect(handlers.onDismissError).toHaveBeenCalled();
  });
});
