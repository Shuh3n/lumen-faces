import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { type Backend, installBackend } from "../../api";
import { useSettingsStore } from "../../state/settings-store";
import { SettingsDialog } from "./SettingsDialog";

function renderDialog() {
  installBackend({ api: { projectSummary: async () => null, updateConsent: async () => "disabled" } } as unknown as Backend);
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <SettingsDialog open onOpenChange={() => {}} />
    </QueryClientProvider>,
  );
}

afterEach(() => {
  installBackend(null);
  useSettingsStore.setState({ lowPower: false });
});

describe("SettingsDialog low-power mode", () => {
  it("explains the trade-off and starts off", async () => {
    renderDialog();
    await userEvent.click(screen.getByRole("button", { name: "Advanced options" }));
    const toggle = screen.getByRole("checkbox", { name: "Keep the computer usable" });
    expect(toggle).not.toBeChecked();
    expect(screen.getByText("Keeps the computer usable while processing, but it is slower.")).toBeInTheDocument();
  });

  it("saves the choice in the settings", async () => {
    renderDialog();
    await userEvent.click(screen.getByRole("button", { name: "Advanced options" }));
    await userEvent.click(screen.getByRole("checkbox", { name: "Keep the computer usable" }));
    expect(useSettingsStore.getState().lowPower).toBe(true);
  });
});

describe("SettingsDialog updates", () => {
  it("offers the switch for the update check next to the language", async () => {
    renderDialog();
    expect(await screen.findByRole("checkbox", { name: "Check for new versions when Lumen starts" })).not.toBeChecked();
  });
});
