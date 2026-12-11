import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { FileDropHandlers } from "../../api";
import { AddPersonForm } from "./AddPersonForm";

const picked = vi.hoisted(() => ({ paths: [] as string[], drops: null as FileDropHandlers | null }));

vi.mock("../../api", () => ({
  pickImages: async () => picked.paths,
  listenFileDrops: async (handlers: FileDropHandlers) => {
    picked.drops = handlers;
    return () => {};
  },
}));

function setup(disabled = false) {
  const onAdd = vi.fn();
  render(<AddPersonForm disabled={disabled} onAdd={onAdd} />);
  return onAdd;
}

beforeEach(() => {
  picked.paths = [];
  picked.drops = null;
});

describe("AddPersonForm", () => {
  it("cannot add anyone until there is a name and a photo, and says which one is missing", async () => {
    setup();
    const add = screen.getByRole("button", { name: "Add person" });
    expect(add).toBeDisabled();
    expect(screen.getByText("Type the name to continue.")).toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("The person's name"), "Ana Perez");
    expect(screen.getByText("Choose at least one photo to continue.")).toBeInTheDocument();
    expect(add).toBeDisabled();
  });

  it("adds the person with the photos chosen from the computer", async () => {
    picked.paths = ["C:\\Pics\\a.jpg", "C:\\Pics\\b.PNG"];
    const onAdd = setup();
    await userEvent.type(screen.getByLabelText("The person's name"), "  Ana Perez ");
    await userEvent.click(screen.getByRole("button", { name: "Choose photos from my computer" }));
    expect(screen.getByText("2 photos chosen")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Add person" }));
    expect(onAdd).toHaveBeenCalledWith("Ana Perez", ["C:\\Pics\\a.jpg", "C:\\Pics\\b.PNG"]);
    expect(screen.getByLabelText("The person's name")).toHaveValue("");
  });

  it("takes dropped photos, ignores other files and lets a photo be removed", async () => {
    setup();
    await screen.findByText("Drag this person's photos here");
    await vi.waitFor(() => expect(picked.drops).not.toBeNull());
    const { act } = await import("@testing-library/react");
    act(() => picked.drops?.onDrop(["C:\\x\\a.jpg", "C:\\x\\notes.pdf", "C:\\x\\a.jpg"]));
    expect(screen.getByText("1 photo chosen")).toBeInTheDocument();
    expect(screen.getByText("1 file was ignored: only JPG or PNG photos are used.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Remove a.jpg" }));
    expect(screen.queryByText("1 photo chosen")).not.toBeInTheDocument();
  });
});
