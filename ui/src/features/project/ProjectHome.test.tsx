import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { type Backend, installBackend, type ProjectSummary } from "../../api";
import { initialJobState, useJobStore } from "../../state/job-store";
import { ProjectHome } from "./ProjectHome";

const summary: ProjectSummary = {
  name: "Camp",
  dir: "C:\Camp",
  counts: { pending: 0, processing: 0, done: 0, failed: 0, missing: 0, unsupported: 0, total: 0 },
  peopleCount: 3,
  decisions: { auto: 0, review: 0, unknown: 0, manual: 0, rejected: 0 },
  activeModel: null,
  roots: [],
  recovery: null,
};

function renderHome(value: ProjectSummary = summary) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <ProjectHome summary={value} onOpenSettings={() => {}} onOpenReview={() => {}} onOpenPeople={() => {}} />
    </QueryClientProvider>,
  );
}

afterEach(() => {
  useJobStore.setState({ ...initialJobState });
  vi.restoreAllMocks();
});

describe("ProjectHome hand-off", () => {
  it("'Next' closes the card, opens the next one, scrolls to it and focuses its heading", async () => {
    const scroll = vi.spyOn(Element.prototype, "scrollIntoView");
    renderHome();
    // Photos is the current step; open People by hand, then hand off.
    await userEvent.click(screen.getByRole("button", { name: /People/ }));
    expect(screen.getByRole("button", { name: /People/ })).toHaveAttribute("aria-expanded", "true");
    await userEvent.click(await screen.findByRole("button", { name: "Next: choose the event photos" }));

    expect(screen.getByRole("button", { name: /People/ })).toHaveAttribute("aria-expanded", "false");
    expect(screen.getByRole("button", { name: /Photos/ })).toHaveAttribute("aria-expanded", "true");
    // Focus follows the hand-off in an effect that runs after the new card renders: wait for it.
    await waitFor(() => expect(screen.getByRole("heading", { name: /Photos/, level: 2 })).toHaveFocus());
    expect(scroll).toHaveBeenCalled();
  });

  it("sends 'First, add the people' back to step 1", async () => {
    renderHome({
      ...summary,
      peopleCount: 0,
      counts: { ...summary.counts, pending: 10, total: 10 },
      roots: [{ id: 1, path: "D:\Photos", label: "Photos", available: true }],
    });
    // With nobody added, People is the current step: open Photos by hand.
    await userEvent.click(screen.getByRole("button", { name: /Photos/ }));
    await userEvent.click(await screen.findByRole("button", { name: "First, add the people" }));
    expect(screen.getByRole("button", { name: /People/ })).toHaveAttribute("aria-expanded", "true");
    // Focus follows the hand-off in an effect that runs after the new card renders: wait for it.
    await waitFor(() => expect(screen.getByRole("heading", { name: /People/, level: 2 })).toHaveFocus());
  });

  it("shows no 'To do' pill and keeps results open with a 'To check' badge while faces need a look", () => {
    renderHome({
      ...summary,
      counts: { ...summary.counts, done: 10, total: 10 },
      decisions: { auto: 5, review: 2, unknown: 1, manual: 0, rejected: 0 },
    });
    expect(screen.queryByText("To do")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Results.*To check/ })).toBeInTheDocument();
  });

  it("tells the person when Lumen repaired the project, until they dismiss it", async () => {
    const dismissRecoveryNotice = vi.fn().mockResolvedValue(null);
    installBackend({
      api: { dismissRecoveryNotice, projectSummary: vi.fn().mockResolvedValue(null), lastExport: vi.fn().mockResolvedValue(null) },
    } as unknown as Backend);
    renderHome({ ...summary, recovery: { restoredAt: 1_772_625_600 } });
    expect(screen.getByText("Lumen repaired your project")).toBeInTheDocument();
    expect(screen.getByText(/Whatever you did most recently may be missing/)).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Got it" }));
    expect(dismissRecoveryNotice).toHaveBeenCalledOnce();
    installBackend(null);
  });

  it("shows nothing about repairs for a healthy project", () => {
    renderHome();
    expect(screen.queryByText("Lumen repaired your project")).not.toBeInTheDocument();
  });
});
