import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError, type Backend, installBackend, type UpdateConsent } from "../../api";
import { UpdateCheckSetting } from "./UpdateCheckSetting";

function setup(consent: UpdateConsent, setUpdateConsent = vi.fn().mockResolvedValue(null)) {
  installBackend({ api: { updateConsent: async () => consent, setUpdateConsent } } as unknown as Backend);
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <UpdateCheckSetting />
    </QueryClientProvider>,
  );
  return setUpdateConsent;
}

afterEach(() => installBackend(null));

describe("UpdateCheckSetting", () => {
  it("explains what the check does and does not send", async () => {
    setup("disabled");
    await screen.findByRole("checkbox", { name: "Check for new versions when Lumen starts" });
    expect(screen.getByText(/only to read the latest version number and release notes/)).toBeInTheDocument();
    expect(screen.getByText(/No photos, faces or project data are sent/)).toBeInTheDocument();
  });

  it("is off until the person agrees", async () => {
    setup("unanswered");
    expect(await screen.findByRole("checkbox", { name: /Check for new versions/ })).not.toBeChecked();
  });

  it("shows a saved yes as on", async () => {
    setup("enabled");
    await waitFor(() => expect(screen.getByRole("checkbox", { name: /Check for new versions/ })).toBeChecked());
  });

  it("turns the check on and off, saving each answer", async () => {
    const save = setup("disabled");
    const toggle = await screen.findByRole("checkbox", { name: /Check for new versions/ });
    await userEvent.click(toggle);
    expect(save).toHaveBeenLastCalledWith(true);
    await waitFor(() => expect(toggle).toBeChecked());
    await userEvent.click(toggle);
    expect(save).toHaveBeenLastCalledWith(false);
    await waitFor(() => expect(toggle).not.toBeChecked());
  });

  it("says so when the answer could not be saved and keeps the old one", async () => {
    setup("disabled", vi.fn().mockRejectedValue(new ApiError({ code: "files", message: "x" })));
    const toggle = await screen.findByRole("checkbox", { name: /Check for new versions/ });
    await userEvent.click(toggle);
    expect(await screen.findByRole("alert")).toHaveTextContent("could not be saved");
    expect(toggle).not.toBeChecked();
  });
});
