import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError, type Backend, installBackend, type UpdateConsent, type UpdateNotice } from "../../api";
import { UpdateBanner } from "./UpdateBanner";

const NEWER: UpdateNotice = { version: "0.2.0", notes: "Faster scans.\n- Fixes a crash" };

function setup(options: {
  consent?: UpdateConsent;
  notice?: UpdateNotice | null;
  openDownloadPage?: () => Promise<null>;
}) {
  const checkForUpdate = vi.fn().mockResolvedValue(options.notice ?? null);
  const openDownloadPage = options.openDownloadPage ?? vi.fn().mockResolvedValue(null);
  installBackend({
    api: { updateConsent: async () => options.consent ?? "enabled", checkForUpdate, openDownloadPage },
  } as unknown as Backend);
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <UpdateBanner />
    </QueryClientProvider>,
  );
  return { checkForUpdate, openDownloadPage };
}

afterEach(() => installBackend(null));

describe("UpdateBanner", () => {
  it("announces the new version with its release notes", async () => {
    setup({ notice: NEWER });
    const banner = await screen.findByRole("status");
    expect(banner).toHaveTextContent("A new version is available (0.2.0)");
    expect(banner).toHaveTextContent("Faster scans.");
    expect(banner).toHaveTextContent("- Fixes a crash");
    expect(screen.getByRole("button", { name: "Download" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Later" })).toBeInTheDocument();
  });

  it("shows the notes as plain text, never as markup", async () => {
    setup({ notice: { version: "0.2.0", notes: '<img src=x onerror="alert(1)"><b>bold</b>' } });
    const banner = await screen.findByRole("status");
    expect(banner).toHaveTextContent('<img src=x onerror="alert(1)"><b>bold</b>');
    expect(banner.querySelector("img, b")).toBeNull();
  });

  it("hides for this session when the person says later", async () => {
    setup({ notice: NEWER });
    await userEvent.click(await screen.findByRole("button", { name: "Later" }));
    await waitFor(() => expect(screen.queryByRole("status")).not.toBeInTheDocument());
  });

  it("opens the download page, asking for no address", async () => {
    const { openDownloadPage } = setup({ notice: NEWER });
    await userEvent.click(await screen.findByRole("button", { name: "Download" }));
    expect(openDownloadPage).toHaveBeenCalledWith();
  });

  it("says plainly when the browser could not be opened", async () => {
    setup({ notice: NEWER, openDownloadPage: vi.fn().mockRejectedValue(new ApiError({ code: "cannot_open_page", message: "x" })) });
    await userEvent.click(await screen.findByRole("button", { name: "Download" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("lumen.orixdevs.com");
    expect(screen.getByRole("button", { name: "Download" })).toBeInTheDocument();
  });

  it("shows nothing when there is no newer version", async () => {
    const { checkForUpdate } = setup({ notice: null });
    await waitFor(() => expect(checkForUpdate).toHaveBeenCalled());
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it.each(["unanswered", "disabled"] as const)("does not even look when the answer is %s", async (consent) => {
    const { checkForUpdate } = setup({ consent, notice: NEWER });
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(checkForUpdate).not.toHaveBeenCalled();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("stays silent when the check itself fails", async () => {
    installBackend({
      api: { updateConsent: async () => "enabled", checkForUpdate: vi.fn().mockRejectedValue(new Error("offline")) },
    } as unknown as Backend);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <UpdateBanner />
      </QueryClientProvider>,
    );
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});
