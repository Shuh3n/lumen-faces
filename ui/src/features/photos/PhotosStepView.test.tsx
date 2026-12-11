import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { PhotosStepView, type PhotosStepViewProps } from "./PhotosStepView";
import { ProgressAnnouncer } from "./ProcessingPanel";

const counts = { pending: 1770, processing: 0, done: 1230, failed: 0, missing: 0, unsupported: 0, total: 3000 };

function setup(overrides: Partial<PhotosStepViewProps> = {}) {
  const handlers = {
    onGoToPeople: vi.fn(),
    onNext: vi.fn(),
    onAddFolder: vi.fn(),
    onRemapRoot: vi.fn(),
    onRemoveRoot: vi.fn(),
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
    // Pause is the main control; stopping is a quiet, plainly worded extra.
    expect(screen.getByRole("button", { name: "Stop searching" })).toBeEnabled();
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
    expect(screen.getByRole("button", { name: "Stop searching" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Pause" })).toBeDisabled();
  });

  it("asks before stopping and explains that nothing is lost", async () => {
    const handlers = setup(running);
    await userEvent.click(screen.getByRole("button", { name: "Stop searching" }));
    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).getByText(/stay saved/)).toBeInTheDocument();
    expect(handlers.onStop).not.toHaveBeenCalled();

    await userEvent.click(within(dialog).getByRole("button", { name: "No, keep going" }));
    expect(handlers.onStop).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("stops only after the person confirms", async () => {
    const handlers = setup(running);
    await userEvent.click(screen.getByRole("button", { name: "Stop searching" }));
    await userEvent.click(await screen.findByRole("button", { name: "Yes, stop" }));
    expect(handlers.onStop).toHaveBeenCalledOnce();
  });

  it("shows honest progress: time left, counts, engine, and that closing is safe", () => {
    setup({ ...running, engine: "gpu" });
    expect(screen.getByText("About 4 minutes left · 1,230 of 3,000 photos")).toBeInTheDocument();
    expect(screen.queryByText(/photos per second/)).not.toBeInTheDocument();
    expect(screen.getByText("Using your graphics card")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "41");
  });

  it("puts the safe-to-close sentence right under the progress bar", () => {
    setup(running);
    const bar = screen.getByRole("progressbar");
    const safe = screen.getByText("You can close Lumen safely. It saves everything and picks up where it left off.");
    expect(bar.compareDocumentPosition(safe) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // Nothing but the bar and this sentence sits between them.
    expect(bar.parentElement).toBe(safe.parentElement);
    expect(bar.nextElementSibling).toBe(safe);
  });

  it("moves focus to the new block's heading when the run starts", () => {
    setup({ runState: "starting", progress: null });
    expect(screen.getByRole("heading", { name: "Getting ready…" })).toHaveFocus();
  });

  it("does not use opacity to show that the bar is paused", () => {
    setup({ ...running, runState: "paused" });
    const fill = screen.getByRole("progressbar").firstElementChild;
    expect(fill?.className).not.toMatch(/opacity/);
    expect(fill).toHaveClass("bg-border-strong");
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

  it("does not offer to find people when nobody has been added; it sends them to step 1", async () => {
    const handlers = setup({ peopleCount: 0, counts: { ...counts, pending: 3000, done: 0 } });
    expect(screen.queryByRole("button", { name: /Find people|Continue finding people/ })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "First, add the people" }));
    expect(handlers.onGoToPeople).toHaveBeenCalledOnce();
    expect(handlers.onStart).not.toHaveBeenCalled();
  });

  it("ends a finished step with a primary button to the results", async () => {
    const handlers = setup({ counts: { ...counts, pending: 0, done: 3000 } });
    await userEvent.click(screen.getByRole("button", { name: "Next: see the results" }));
    expect(handlers.onNext).toHaveBeenCalledOnce();
  });

  it("does not offer the next step while photos are still waiting", () => {
    setup();
    expect(screen.queryByRole("button", { name: "Next: see the results" })).not.toBeInTheDocument();
  });

  it("names the job that holds the slot instead of a bare 'busy'", () => {
    setup({ busy: true, busyJob: "enroll" });
    expect(screen.getByText("Lumen is reading the people right now. You can continue when it finishes.")).toBeInTheDocument();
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

  it("removes a folder only after confirming, and says the photos on disk stay", async () => {
    const handlers = setup();
    await userEvent.click(screen.getByRole("button", { name: "Remove the folder Camp" }));
    expect(handlers.onRemoveRoot).not.toHaveBeenCalled();
    expect(screen.getByText("Your photos on the disk are not touched.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Yes, remove" }));
    expect(handlers.onRemoveRoot).toHaveBeenCalledWith(1);
  });

  it("says which image formats Lumen reads", () => {
    setup();
    expect(screen.getByText(/JPG, JPEG and PNG/)).toBeInTheDocument();
  });

  it("explains problem photos in plain language behind a disclosure", async () => {
    setup({
      counts: { ...counts, pending: 0, done: 2995, failed: 2, unsupported: 1, missing: 2, total: 3000 },
    });
    expect(screen.getByText("5 photos could not be used. The rest carried on.")).toBeInTheDocument();
    expect(screen.queryByText(/may be damaged/)).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Show details" }));
    expect(screen.getByText("2 photos could not be read")).toBeInTheDocument();
    expect(screen.getByText("1 photo is in a format Lumen can't open")).toBeInTheDocument();
    expect(screen.getByText("2 photos can't be found anymore")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Look again" })).toBeInTheDocument();
  });

  it("announces scan progress once: the bar has a fixed label, the live text carries the count", () => {
    setup({ isScanning: true, scan: { found: 42, hashed: 10 } });
    expect(screen.getByRole("progressbar")).toHaveAccessibleName("Looking for photos");
    expect(screen.getAllByText(/42 found so far/)).toHaveLength(1);
  });

  it("disables starting while another task holds the job slot", () => {
    setup({ busy: true });
    expect(screen.getByRole("button", { name: "Continue finding people" })).toBeDisabled();
  });

  it("shows an error as a sentence with a way to retry", async () => {
    const handlers = setup({ error: { code: "folder_not_found", message: "That folder can't be found." } });
    expect(screen.getByRole("alert")).toHaveTextContent("That folder can't be found.");
    expect(screen.getByRole("alert")).not.toHaveTextContent("folder_not_found");
    await userEvent.click(within(screen.getByRole("alert")).getByRole("button", { name: "Close message" }));
    expect(handlers.onDismissError).toHaveBeenCalled();
  });
});

describe("ProgressAnnouncer", () => {
  it("speaks only when the percent crosses a multiple of 10", () => {
    const { rerender } = render(<ProgressAnnouncer percent={3} />);
    const region = screen.getByRole("status");
    expect(region).toHaveAttribute("aria-live", "polite");
    expect(region).toHaveTextContent("");

    rerender(<ProgressAnnouncer percent={10} />);
    expect(region).toHaveTextContent("10% of the photos checked");

    for (const percent of [11, 15, 19]) {
      rerender(<ProgressAnnouncer percent={percent} />);
      expect(region).toHaveTextContent("10% of the photos checked");
    }

    rerender(<ProgressAnnouncer percent={20} />);
    expect(region).toHaveTextContent("20% of the photos checked");
  });

  it("stays silent when there is no percent yet", () => {
    render(<ProgressAnnouncer percent={null} />);
    expect(screen.getByRole("status")).toHaveTextContent("");
  });

  it("is part of the processing panel", () => {
    setup(running);
    expect(screen.getAllByRole("status").some((el) => el.textContent === "40% of the photos checked")).toBe(true);
  });
});

describe("PhotosStepView hardening notices", () => {
  const usb = { id: 2, path: "E:\\USB", label: "USB drive", available: false };
  const afterRun = (photos: number) => ({
    counts: { ...counts, pending: photos, done: 3000 - photos },
    roots: [{ id: 1, path: "D:\\Camp", label: "Camp", available: true }, usb],
    processResult: {
      counts: { ...counts, pending: photos, done: 3000 - photos },
      stoppedEarly: false,
      waiting: [{ rootId: 2, label: "USB drive", path: "E:\\USB", photos }],
    },
  });

  it("says how many photos wait for which drive, calmly, and lets the person choose where it is now", async () => {
    const handlers = setup(afterRun(40));
    const notice = screen.getByText("40 photos are waiting for you to connect “USB drive”.").closest('[role="status"]');
    expect(notice).not.toBeNull();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(within(notice as HTMLElement).getByText(/Your photos are safe/)).toBeInTheDocument();

    await userEvent.click(within(notice as HTMLElement).getByRole("button", { name: "Choose where it is now" }));
    expect(handlers.onRemapRoot).toHaveBeenCalledWith(2);
    await userEvent.click(within(notice as HTMLElement).getByRole("button", { name: "Look again" }));
    expect(handlers.onRescan).toHaveBeenCalledOnce();
  });

  it("uses the singular for one photo", () => {
    setup(afterRun(1));
    expect(screen.getByText("1 photo is waiting for you to connect “USB drive”.")).toBeInTheDocument();
  });

  it("stops talking about the drive once it is connected again", () => {
    const state = afterRun(40);
    setup({ ...state, roots: state.roots.map((root) => ({ ...root, available: true })) });
    expect(screen.queryByText(/waiting for you to connect/)).not.toBeInTheDocument();
  });

  it("tells, during the run, that photos on a missing drive are skipped for now", () => {
    setup({ ...running, unreachable: [{ rootId: 2, path: "E:\\USB", label: "USB drive" }] });
    expect(screen.getByText(/not connected: USB drive/).closest('[role="status"]')).not.toBeNull();
  });

  it("warns once, without alarm, that the safety copy could not be saved for lack of space", () => {
    setup({ ...running, backupWarning: { code: "no_space" } });
    const notice = screen.getByText(/isn't enough free space to save a safety copy/).closest('[role="status"]');
    expect(notice).not.toBeNull();
    expect(screen.getByText(/Your work is still being saved/)).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("explains repeated photos and photos that left their folder inside the problem disclosure", async () => {
    setup({
      counts: { ...counts, pending: 0, done: 3000 },
      scanResult: {
        inserted: 0, unchanged: 3000, moved: 0, reappeared: 0, missing: 0, files: 3000, unreadable: 0,
        unavailableRoots: [], duplicates: 4, stale: 1,
      },
    });
    expect(screen.getByText("Good to know")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Show details" }));
    expect(screen.getByText("4 photos are repeated and counted only once")).toBeInTheDocument();
    expect(screen.getByText("1 photo is no longer in its folder")).toBeInTheDocument();
  });

  it("does not call repeated photos a problem when nothing else went wrong", () => {
    setup({
      counts: { ...counts, pending: 0, done: 3000 },
      scanResult: {
        inserted: 0, unchanged: 3000, moved: 0, reappeared: 0, missing: 0, files: 3000, unreadable: 0,
        unavailableRoots: [], duplicates: 2, stale: 0,
      },
    });
    expect(screen.queryByText(/could not be used/)).not.toBeInTheDocument();
  });
});
