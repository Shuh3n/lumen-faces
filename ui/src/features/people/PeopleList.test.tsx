import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { PeopleList } from "./PeopleList";

const data = vi.hoisted(() => ({
  people: [] as Array<{ name: string; photos: string[] }>,
}));

const picked = vi.hoisted(() => ({ paths: [] as string[] }));

vi.mock("../../api", () => ({
  pickImages: async () => picked.paths,
  api: {
    peoplePhotos: async () => data.people,
    previewImage: async (path: string) =>
      `data:image/jpeg;base64,${path.length}`,
  },
}));

function setup(
  onUpdate?: (name: string, add: string[], remove: string[]) => void,
) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PeopleList version={1} onUpdate={onUpdate} />
    </QueryClientProvider>,
  );
}

describe("PeopleList", () => {
  it("shows nothing while nobody has been added", () => {
    data.people = [];
    setup();
    expect(screen.queryByRole("heading")).not.toBeInTheDocument();
  });

  it("lists each person with a count and opens their photos large", async () => {
    data.people = [
      { name: "Ana Perez", photos: ["C:\\p\\001\\a.jpg", "C:\\p\\001\\b.jpg"] },
    ];
    setup();
    expect(await screen.findByText("1 person added")).toBeInTheDocument();
    expect(screen.getByText("Ana Perez")).toBeInTheDocument();
    expect(screen.getByText("2 photos")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /Ana Perez/ }));
    await userEvent.click(
      await screen.findByRole("button", { name: "See b.jpg larger" }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByRole("heading", { name: "Ana Perez" }),
    ).toBeInTheDocument();
  });

  it("removes a photo, swaps one and adds more, but keeps the last photo", async () => {
    data.people = [
      { name: "Ana Perez", photos: ["C:\\p\\a.jpg", "C:\\p\\b.jpg"] },
    ];
    const onUpdate = vi.fn();
    setup(onUpdate);
    await userEvent.click(
      await screen.findByRole("button", { name: /Ana Perez/ }),
    );

    picked.paths = ["C:\\new\\n1.jpg", "C:\\new\\n2.png"];
    await userEvent.click(
      screen.getByRole("button", { name: "Add more photos" }),
    );
    expect(onUpdate).toHaveBeenLastCalledWith(
      "Ana Perez",
      ["C:\\new\\n1.jpg", "C:\\new\\n2.png"],
      [],
    );

    await userEvent.click(
      screen.getByRole("button", { name: "See a.jpg larger" }),
    );
    picked.paths = ["C:\\new\\z.jpg"];
    await userEvent.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: "Choose another photo",
      }),
    );
    expect(onUpdate).toHaveBeenLastCalledWith(
      "Ana Perez",
      ["C:\\new\\z.jpg"],
      ["C:\\p\\a.jpg"],
    );

    await userEvent.click(
      screen.getByRole("button", { name: "See b.jpg larger" }),
    );
    await userEvent.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: "Remove this photo",
      }),
    );
    expect(onUpdate).toHaveBeenLastCalledWith(
      "Ana Perez",
      [],
      ["C:\\p\\b.jpg"],
    );
  });

  it("does not let the only photo of a person be removed", async () => {
    data.people = [{ name: "Ana Perez", photos: ["C:\\p\\a.jpg"] }];
    const onUpdate = vi.fn();
    setup(onUpdate);
    await userEvent.click(
      await screen.findByRole("button", { name: /Ana Perez/ }),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "See a.jpg larger" }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByRole("button", { name: "Remove this photo" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByText(/keeps at least one photo/),
    ).toBeInTheDocument();
  });
});
