import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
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

    await user.click(screen.getByRole("button", { name: "Open Camp 2026" }));

    // Step 3 is the current one for a finished project: its numbers are visible.
    expect(await screen.findByText("Who appears in which photos", {}, { timeout: 4000 })).toBeInTheDocument();
    expect(screen.getByText("Recognized")).toBeInTheDocument();
    expect(screen.getByText("Checking the results is coming soon")).toBeInTheDocument();

    // All three steps are listed, the first two done.
    for (const name of ["People", "Photos", "Results"]) {
      expect(screen.getByRole("button", { name: new RegExp(name) })).toBeInTheDocument();
    }
    expect(screen.getByRole("button", { name: /People.*Done/ })).toBeInTheDocument();

    // New project requires consent first.
    await user.click(screen.getByRole("button", { name: /Close project/ }));
    await user.click(await screen.findByRole("button", { name: "New project" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("button", { name: "Continue" })).toBeDisabled();
  }, 15_000);
});
