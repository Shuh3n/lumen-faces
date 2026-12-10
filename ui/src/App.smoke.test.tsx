import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { App } from "./App";
import { installMock } from "./mock";

// End-to-end smoke test through the real screens, hooks and stores, against the dev mock.
describe("App with the mock backend", () => {
  it("opens a finished recent project and shows the three steps with results", async () => {
    installMock();
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <App />
      </QueryClientProvider>,
    );

    expect(await screen.findByRole("heading", { name: "Welcome to Lumen" })).toBeInTheDocument();
    // A missing project is shown, but cannot be opened.
    expect(await screen.findByRole("button", { name: "Open Old event" })).toBeDisabled();
    // The latest project is the dominant way back in.
    expect(screen.getByRole("button", { name: /Continue Camp 2026/ })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /Continue Camp 2026/ }));

    // Step 3 is the current one for a finished project: its numbers are visible.
    expect(await screen.findByText("Who appears in which photos", {}, { timeout: 4000 })).toBeInTheDocument();
    expect(screen.getByText("Recognized")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Check 63 faces" })).toBeInTheDocument();
    // Some faces still need a look, so the last step is open, not "Done".
    expect(screen.getByRole("button", { name: /Results.*To check/ })).toBeInTheDocument();

    // All three steps are listed, the first two done.
    for (const name of ["People", "Photos", "Results"]) {
      expect(screen.getByRole("button", { name: new RegExp(name) })).toBeInTheDocument();
    }
    expect(screen.getByRole("button", { name: /People.*Done/ })).toBeInTheDocument();

    // New project requires consent first.
    await user.click(screen.getByRole("button", { name: /Back to start/ }));
    await user.click(await screen.findByRole("button", { name: "New project" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Continue" }));
    expect(within(dialog).getByText("Tick the box to continue.")).toBeInTheDocument();
  }, 15_000);

  it("lists the people nobody named and turns one into a person when given a name", async () => {
    installMock();
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <App />
      </QueryClientProvider>,
    );
    await user.click(await screen.findByRole("button", { name: /Continue Camp 2026/ }));

    const list = await screen.findByRole("list", { name: "People without a name" }, { timeout: 4000 });
    const first = within(list).getAllByRole("listitem")[0]!;
    expect(within(first).getByText("Person A")).toBeInTheDocument();
    expect(within(first).getByText("14 photos")).toBeInTheDocument();
    expect(screen.getByText("Unidentified: 17 photos")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    await user.type(screen.getByRole("textbox", { name: "Name for Person A" }), "Lucas");
    await user.click(screen.getByRole("button", { name: "Save name" }));

    // The person is told who was added, and focus lands on that message.
    const added = await screen.findByText("Lucas was added with 14 photos.", {}, { timeout: 5000 });
    expect(added.closest("[role=status]")).toHaveFocus();

    // The group is gone and the next one took its letter.
    await waitFor(() => expect(within(screen.getByRole("list", { name: "People without a name" })).getAllByRole("listitem")).toHaveLength(2), {
      timeout: 5000,
    });
    const next = within(screen.getByRole("list", { name: "People without a name" })).getAllByRole("listitem")[0]!;
    expect(within(next).getByText("9 photos")).toBeInTheDocument();
  }, 20_000);
});
