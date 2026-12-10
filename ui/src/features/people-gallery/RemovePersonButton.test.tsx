import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { RemovePersonButton } from "./RemovePersonButton";

describe("RemovePersonButton", () => {
  it("asks first, explaining what goes, what stays and that it cannot be undone", async () => {
    const onConfirm = vi.fn();
    render(<RemovePersonButton name="Ana Pérez" onConfirm={onConfirm} />);
    await userEvent.click(screen.getByRole("button", { name: "Remove Ana Pérez from the project" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Remove Ana Pérez?" });
    expect(within(dialog).getByText(/their name, their reference photos/)).toBeInTheDocument();
    expect(within(dialog).getByText(/photos and the folders you already shared stay/)).toBeInTheDocument();
    expect(within(dialog).getByText("This cannot be undone.")).toBeInTheDocument();
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("keeps the person when the safe choice is taken", async () => {
    const onConfirm = vi.fn();
    render(<RemovePersonButton name="Ana" onConfirm={onConfirm} />);
    await userEvent.click(screen.getByRole("button", { name: /Remove Ana/ }));
    await userEvent.click(await screen.findByRole("button", { name: "No, keep" }));
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("removes only after the explicit yes", async () => {
    const onConfirm = vi.fn();
    render(<RemovePersonButton name="Ana" onConfirm={onConfirm} />);
    await userEvent.click(screen.getByRole("button", { name: /Remove Ana/ }));
    await userEvent.click(await screen.findByRole("button", { name: "Yes, remove" }));
    expect(onConfirm).toHaveBeenCalledOnce();
  });
});
