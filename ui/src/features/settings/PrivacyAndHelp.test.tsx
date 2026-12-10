import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError, type Backend, installBackend } from "../../api";
import { HelpSection, PrivacySection } from "./PrivacyAndHelp";

function install(api: Record<string, unknown>, pickSaveFile: Backend["pickSaveFile"] = async () => "C:\\informe.zip") {
  installBackend({ api, pickSaveFile } as unknown as Backend);
}

function renderWithClient(node: React.ReactNode) {
  return render(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>);
}

afterEach(() => installBackend(null));

describe("HelpSection", () => {
  it("says the report has no photos, names or faces", () => {
    install({});
    render(<HelpSection />);
    expect(screen.getByText(/no photos, no names and no faces/)).toBeInTheDocument();
  });

  it("saves the report where the person chooses and says so", async () => {
    const saveDiagnostics = vi.fn().mockResolvedValue(null);
    install({ saveDiagnostics });
    render(<HelpSection />);
    await userEvent.click(screen.getByRole("button", { name: "Save a report to ask for help" }));
    expect(await screen.findByText(/Report saved/)).toBeInTheDocument();
    expect(saveDiagnostics).toHaveBeenCalledWith("C:\\informe.zip");
  });

  it("does nothing when the save dialog is cancelled", async () => {
    const saveDiagnostics = vi.fn();
    install({ saveDiagnostics }, async () => null);
    render(<HelpSection />);
    await userEvent.click(screen.getByRole("button", { name: "Save a report to ask for help" }));
    expect(saveDiagnostics).not.toHaveBeenCalled();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says plainly when the report could not be saved", async () => {
    install({ saveDiagnostics: vi.fn().mockRejectedValue(new ApiError({ code: "files", message: "x" })) });
    render(<HelpSection />);
    await userEvent.click(screen.getByRole("button", { name: "Save a report to ask for help" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The report could not be saved");
  });
});

describe("PrivacySection", () => {
  it("is plain to find and does not delete anything until the dialog is confirmed", async () => {
    const purgeBiometrics = vi.fn().mockResolvedValue({ faces: 10, referencePhotos: 3, backupsRemoved: 1, thumbnailsRemoved: 2, freshBackup: true });
    install({ purgeBiometrics, projectSummary: vi.fn().mockResolvedValue(null) });
    renderWithClient(<PrivacySection />);
    expect(screen.getByRole("heading", { name: "Privacy" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Delete the face data…" }));
    expect(purgeBiometrics).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole("checkbox"));
    await userEvent.click(screen.getByRole("button", { name: "Delete the face data" }));
    expect(await screen.findByRole("heading", { name: "The face data was deleted" })).toBeInTheDocument();
    expect(purgeBiometrics).toHaveBeenCalledOnce();
  });

  it("tells the person to wait when something else is running", async () => {
    install({
      purgeBiometrics: vi.fn().mockRejectedValue(new ApiError({ code: "busy", message: "busy" })),
      projectSummary: vi.fn(),
    });
    renderWithClient(<PrivacySection />);
    await userEvent.click(screen.getByRole("button", { name: "Delete the face data…" }));
    await userEvent.click(screen.getByRole("checkbox"));
    await userEvent.click(screen.getByRole("button", { name: "Delete the face data" }));
    expect(await screen.findByText("Wait until the current task finishes, then try again.")).toBeInTheDocument();
  });
});
