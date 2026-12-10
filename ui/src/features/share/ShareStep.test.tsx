import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Backend, installBackend, type ProjectSummary } from "../../api";
import { useJobStore } from "../../state/job-store";
import { useShareStore } from "../../state/share-store";
import { ShareStep } from "./ShareStep";

const summary = { name: "Camp", decisions: { review: 0 } } as unknown as ProjectSummary;

function setup() {
  const exportPreview = vi.fn().mockResolvedValue({ people: [], photoCount: 3, toCheck: 0 });
  const startExport = vi.fn().mockResolvedValue(null);
  installBackend({
    api: { exportPreview, startExport, lastExport: vi.fn().mockResolvedValue(null) },
    events: {},
    pickFolder: vi.fn().mockResolvedValue("D:\Out"),
  } as unknown as Backend);
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <ShareStep summary={summary} onReview={() => {}} />
    </QueryClientProvider>,
  );
  return { exportPreview, startExport };
}

describe("ShareStep and the unidentified folder", () => {
  beforeEach(() => {
    useShareStore.getState().reset();
    useJobStore.getState().dispatch({ type: "reset" });
  });
  afterEach(() => installBackend(null));

  it("leaves it out of the preview and the export by default", async () => {
    const { exportPreview, startExport } = setup();
    await waitFor(() => expect(exportPreview).toHaveBeenCalled());
    expect(exportPreview.mock.calls[0]?.[0]).toMatchObject({ includeUnidentified: false });
    await userEvent.setup().click(screen.getByRole("button", { name: /Choose where to save/ }));
    await waitFor(() => expect(startExport).toHaveBeenCalled());
    expect(startExport.mock.calls[0]?.[1]).toMatchObject({ includeUnidentified: false });
  });

  it("asks the preview again and sends it with the export once ticked", async () => {
    const { exportPreview, startExport } = setup();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("checkbox", { name: /Unidentified/ }));
    await waitFor(() =>
      expect(exportPreview).toHaveBeenLastCalledWith(expect.objectContaining({ includeUnidentified: true })),
    );
    await user.click(screen.getByRole("button", { name: /Choose where to save/ }));
    await waitFor(() => expect(startExport).toHaveBeenCalled());
    expect(startExport.mock.calls[0]?.[1]).toMatchObject({ includeUnidentified: true });
  });
});
