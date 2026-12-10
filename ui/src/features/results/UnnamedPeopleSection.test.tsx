import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Backend, installBackend, type UnnamedPersonDto } from "../../api";
import { NamedConfirmation, UnnamedPeopleSection, type UnnamedPeopleSectionProps } from "./UnnamedPeopleSection";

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

  it("hints at what to type and why Save is waiting", async () => {
    setup();
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    const input = screen.getByRole("textbox", { name: "Name for Person A" });
    expect(input).toHaveAttribute("placeholder", "For example: Maria Lopez");
    expect(input).toHaveAccessibleDescription("Type a name to enable Save name.");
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

  it("returns focus to the button that opened the form when cancelled", async () => {
    setup();
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Give a name to Person A" })).toHaveFocus());
  });

  it("titles the section for unidentified photos when nobody was grouped", () => {
    setup({ people: [] });
    expect(screen.getByRole("heading", { name: "Unidentified photos" })).toBeInTheDocument();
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

  it("closes the name form once the name was saved", async () => {
    const props = { people: [a, b], unidentifiedPhotos: 0, disabled: false, error: null, onName: vi.fn(), onDismissError: () => {} };
    const { rerender } = render(<UnnamedPeopleSection {...props} savingKey={null} />);
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    await userEvent.type(screen.getByRole("textbox"), "Ana");
    rerender(<UnnamedPeopleSection {...props} savingKey={11} />);
    rerender(<UnnamedPeopleSection {...props} savingKey={null} />);
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  });

  it("keeps the name form open, with what was typed, when saving failed", async () => {
    const props = { people: [a], unidentifiedPhotos: 0, disabled: false, onName: vi.fn(), onDismissError: () => {} };
    const { rerender } = render(<UnnamedPeopleSection {...props} savingKey={null} error={null} />);
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    await userEvent.type(screen.getByRole("textbox"), "Ana");
    rerender(<UnnamedPeopleSection {...props} savingKey={11} error={null} />);
    rerender(<UnnamedPeopleSection {...props} savingKey={null} error={{ code: "x", message: "No se pudo." }} />);
    expect(screen.getByRole("textbox")).toHaveValue("Ana");
  });

  it("says it is looking while the list loads, even before anything is known", () => {
    setup({ people: [], unidentifiedPhotos: 0, loading: true });
    expect(screen.getByRole("status")).toHaveTextContent("Looking for other people in your photos…");
  });

  it("explains when the list could not be loaded and offers to try again", async () => {
    const onRetryLoad = vi.fn();
    setup({ people: [], unidentifiedPhotos: 0, loadFailed: true, onRetryLoad });
    expect(screen.getByRole("alert")).toHaveTextContent("Lumen couldn't look for other people in your photos.");
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(onRetryLoad).toHaveBeenCalledOnce();
  });

  it("tells that someone is naming a person starts, so an old confirmation can go", async () => {
    const onStartNaming = vi.fn();
    setup({ onStartNaming });
    await userEvent.click(screen.getByRole("button", { name: "Give a name to Person A" }));
    expect(onStartNaming).toHaveBeenCalledOnce();
  });
});

describe("NamedConfirmation", () => {
  it("keeps an empty polite live region ready, so the next message is announced", () => {
    render(<NamedConfirmation confirmation={null} />);
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });

  it("confirms who was added and with how many photos", () => {
    render(<NamedConfirmation confirmation={{ name: "Ana", photoCount: 14 }} />);
    const status = screen.getByRole("status");
    expect(status).toHaveTextContent("Ana was added with 14 photos.");
    expect(status).toHaveTextContent("They are now on your list of people");
  });

  it("uses the singular for one photo", () => {
    render(<NamedConfirmation confirmation={{ name: "Luis", photoCount: 1 }} />);
    expect(screen.getByRole("status")).toHaveTextContent("Luis was added with 1 photo.");
  });

  it("can take focus, so keyboard and screen reader users land on the message", () => {
    render(<NamedConfirmation confirmation={{ name: "Ana", photoCount: 14 }} />);
    screen.getByRole("status").focus();
    expect(screen.getByRole("status")).toHaveFocus();
  });
});
