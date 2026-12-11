import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { PeopleList } from "./PeopleList";

const data = vi.hoisted(() => ({
  people: [] as Array<{ name: string; photos: string[] }>,
}));

vi.mock("../../api", () => ({
  api: {
    peoplePhotos: async () => data.people,
    previewImage: async (path: string) =>
      `data:image/jpeg;base64,${path.length}`,
  },
}));

function setup() {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PeopleList version={1} />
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
});
