import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { PurgeDialog, type PurgeStatus } from "./PurgeDialog";

function setup(status: PurgeStatus = "idle", extra: Partial<Parameters<typeof PurgeDialog>[0]> = {}) {
  const onConfirm = vi.fn();
  const onClose = vi.fn();
  render(<PurgeDialog open status={status} onConfirm={onConfirm} onClose={onClose} {...extra} />);
  return { onConfirm, onClose };
}

describe("PurgeDialog", () => {
  it("says in plain words what is deleted, what stays, and that it cannot be undone", () => {
    setup();
    const dialog = screen.getByRole("dialog", { name: "Delete the face data?" });
    const deleted = within(dialog).getByRole("region", { name: "What will be deleted" });
    expect(within(deleted).getByText(/face data Lumen used to recognize people/)).toBeInTheDocument();
    expect(within(deleted).getByText(/reference photos/)).toBeInTheDocument();
    expect(within(deleted).getByText(/older safety copies/)).toBeInTheDocument();
    const kept = within(dialog).getByRole("region", { name: "What stays" });
    expect(within(kept).getByText("Your photos.")).toBeInTheDocument();
    expect(within(kept).getByText("The folders you already shared.")).toBeInTheDocument();
    expect(within(kept).getByText("The names of the people.")).toBeInTheDocument();
    expect(within(dialog).getByText("This cannot be undone.")).toBeInTheDocument();
  });

  it("never uses technical words for faces", () => {
    setup();
    const text = screen.getByRole("dialog").textContent ?? "";
    expect(text).not.toMatch(/embedding|biometric|vector/i);
  });

  it("refuses to delete until the box is ticked, says what is missing and moves focus to the box", async () => {
    const { onConfirm } = setup();
    const confirm = screen.getByRole("button", { name: "Delete the face data" });
    expect(confirm).toBeEnabled();
    await userEvent.click(confirm);
    expect(onConfirm).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent("Tick the box to continue.");
    const box = screen.getByRole("checkbox", { name: "I understand that this cannot be undone." });
    expect(box).toHaveFocus();
    expect(box).toHaveAccessibleDescription("Tick the box to continue.");
  });

  it("deletes only after the explicit tick", async () => {
    const { onConfirm } = setup();
    await userEvent.click(screen.getByRole("checkbox"));
    await userEvent.click(screen.getByRole("button", { name: "Delete the face data" }));
    expect(onConfirm).toHaveBeenCalledOnce();
  });

  it("keeps everything when the person backs out", async () => {
    const { onConfirm, onClose } = setup();
    await userEvent.click(screen.getByRole("button", { name: "No, keep everything" }));
    expect(onClose).toHaveBeenCalledOnce();
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("offers no way out while it is deleting", async () => {
    const { onClose } = setup("working");
    expect(screen.getByRole("button", { name: "No, keep everything" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Deleting…" })).toBeDisabled();
    await userEvent.keyboard("{Escape}");
    expect(onClose).not.toHaveBeenCalled();
  });

  it("shows what was forgotten and that the photos were not touched", async () => {
    const { onClose } = setup("done", { result: { faces: 1520, referencePhotos: 48 } });
    expect(screen.getByRole("heading", { name: "The face data was deleted" })).toBeInTheDocument();
    expect(screen.getByText(/forgot 1,520 faces and 48 reference photos/)).toBeInTheDocument();
    expect(screen.getByText(/were not touched/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("explains a failure in a sentence and lets the person try again", () => {
    setup("error", { errorMessage: "Wait until the current task finishes." });
    expect(screen.getByText("Wait until the current task finishes.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Delete the face data" })).toBeEnabled();
  });
});
