import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError, type Backend, installBackend, type UpdateConsent } from "../../api";
import { UpdateConsentDialog } from "./UpdateConsentDialog";

function setup(consent: UpdateConsent, setUpdateConsent = vi.fn().mockResolvedValue(null)) {
  installBackend({ api: { updateConsent: async () => consent, setUpdateConsent } } as unknown as Backend);
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <UpdateConsentDialog />
    </QueryClientProvider>,
  );
  return setUpdateConsent;
}

afterEach(() => installBackend(null));

describe("UpdateConsentDialog", () => {
  it("asks once, and says what is read and what is never sent", async () => {
    setup("unanswered");
    const dialog = await screen.findByRole("dialog", { name: "Check for new versions?" });
    expect(dialog).toHaveTextContent("GitHub");
    expect(dialog).toHaveTextContent("latest version number and release notes");
    expect(dialog).toHaveTextContent("No photos, faces or project data");
    expect(dialog).toHaveTextContent("Settings");
  });

  it("saves a yes and goes away", async () => {
    const save = setup("unanswered");
    await userEvent.click(await screen.findByRole("button", { name: "Yes, check for updates" }));
    expect(save).toHaveBeenCalledWith(true);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("saves a no and goes away", async () => {
    const save = setup("unanswered");
    await userEvent.click(await screen.findByRole("button", { name: "No, thanks" }));
    expect(save).toHaveBeenCalledWith(false);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("cannot be dismissed without answering", async () => {
    const save = setup("unanswered");
    await screen.findByRole("dialog");
    await userEvent.keyboard("{Escape}");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(save).not.toHaveBeenCalled();
  });

  it("stays open and says so when the answer could not be saved", async () => {
    setup("unanswered", vi.fn().mockRejectedValue(new ApiError({ code: "files", message: "x" })));
    await userEvent.click(await screen.findByRole("button", { name: "Yes, check for updates" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("could not be saved");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it.each(["enabled", "disabled"] as const)("never asks again once the answer is %s", async (consent) => {
    const queried = vi.fn().mockResolvedValue(consent);
    installBackend({ api: { updateConsent: queried } } as unknown as Backend);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <UpdateConsentDialog />
      </QueryClientProvider>,
    );
    await waitFor(() => expect(queried).toHaveBeenCalled());
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
