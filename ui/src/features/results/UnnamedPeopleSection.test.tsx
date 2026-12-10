import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Backend, installBackend, type UnnamedPersonDto } from "../../api";
import { UnnamedPeopleSection, type UnnamedPeopleSectionProps } from "./UnnamedPeopleSection";

const a: UnnamedPersonDto = { key: 11, letter: "A", photoCount: 12, faceCount: 14, representativeFaceId: 11 };
const b: UnnamedPersonDto = { key: 40, letter: "B", photoCount: 1, faceCount: 3, representativeFaceId: 40 };

function setup(overrides: Partial<UnnamedPeopleSectionProps> = {}) {
  const onName = vi.fn();
  render(
    <UnnamedPeopleSection
      people={[a, b]}
      unidentifiedPhotos={23}
      disabled={false}
      savingKey={null}
      error={null}
      onName={onName}
      onDismissError={() => {}}
      {...overrides}
    />,
  );
  return { onName };
}

describe("UnnamedPeopleSection", () => {
  beforeEach(() => installBackend({ thumbUrl: () => "data:," } as unknown as Backend));
  afterEach(() => installBackend(null));

  it("shows nothing when nobody is unnamed and nothing is unidentified", () => {
    const { container } = render(
      <UnnamedPeopleSection
        people={[]}
        unidentifiedPhotos={0}
        disabled={false}
        savingKey={null}
        error={null}
        onName={vi.fn()}
        onDismissError={() => {}}
      />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("lists each unnamed person by letter with how many photos they appear in", () => {
    setup();
    const list = screen.getByRole("list", { name: "People without a name" });
    const items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(within(items[0]!).getByText("Person A")).toBeInTheDocument();
    expect(within(items[0]!).getByText("12 photos")).toBeInTheDocument();
    expect(within(items[1]!).getByText("Person B")).toBeInTheDocument();
    expect(within(items[1]!).getByText("1 photo")).toBeInTheDocument();
  });

  it("says how many photos hold someone Lumen could not place", () => {
    setup();
    expect(screen.getByText("Unidentified: 23 photos")).toBeInTheDocument();
  });

  it("still tells about the unidentified when nobody was grouped", () => {
    setup({ people: [] });
    expect(screen.getByText("Unidentified: 23 photos")).toBeInTheDocument();
    expect(screen.queryByRole("list", { name: "People without a name" })).not.toBeInTheDocument();
  });

  it("gives a name: the person types it and saves", async () => {
    const { onName } = setup();
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    const input = screen.getByRole("textbox", { name: "Name for Person A" });
    expect(input).toHaveFocus();
    await userEvent.type(input, "  Ana Perez ");
    await userEvent.click(screen.getByRole("button", { name: "Save name" }));
    expect(onName).toHaveBeenCalledExactlyOnceWith(11, "Ana Perez");
  });

  it("saves with Enter too", async () => {
    const { onName } = setup();
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person B" }));
    await userEvent.type(screen.getByRole("textbox"), "Luis{Enter}");
    expect(onName).toHaveBeenCalledExactlyOnceWith(40, "Luis");
  });

  it("does not save a blank name", async () => {
    const { onName } = setup();
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    const save = screen.getByRole("button", { name: "Save name" });
    expect(save).toBeDisabled();
    await userEvent.type(screen.getByRole("textbox"), "   ");
    expect(save).toBeDisabled();
    expect(onName).not.toHaveBeenCalled();
  });

  it("closes the form without saving when cancelled", async () => {
    const { onName } = setup();
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    await userEvent.type(screen.getByRole("textbox"), "Ana");
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(onName).not.toHaveBeenCalled();
  });

  it("lets only one person be named at a time", async () => {
    setup();
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person B" }));
    expect(screen.getAllByRole("textbox")).toHaveLength(1);
    expect(screen.getByRole("textbox", { name: "Name for Person B" })).toBeInTheDocument();
  });

  it("keeps the buttons quiet while another job runs", () => {
    setup({ disabled: true });
    expect(screen.getByRole("button", { name: "Give a name to Person A" })).toBeDisabled();
  });

  it("shows progress while the name is being saved", async () => {
    const { rerender } = render(
      <UnnamedPeopleSection
        people={[a]}
        unidentifiedPhotos={0}
        disabled={false}
        savingKey={null}
        error={null}
        onName={vi.fn()}
        onDismissError={() => {}}
      />,
    );
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    await userEvent.type(screen.getByRole("textbox"), "Ana");
    rerender(
      <UnnamedPeopleSection
        people={[a]}
        unidentifiedPhotos={0}
        disabled
        savingKey={11}
        error={null}
        onName={vi.fn()}
        onDismissError={() => {}}
      />,
    );
    expect(screen.getByRole("status")).toHaveTextContent("Saving…");
    expect(screen.getByRole("textbox")).toBeDisabled();
  });

  it("explains a failure in one sentence", () => {
    setup({ error: { code: "name_required", message: "Type a name for this person." } });
    expect(screen.getByRole("alert")).toHaveTextContent("Type a name for this person.");
  });
});
