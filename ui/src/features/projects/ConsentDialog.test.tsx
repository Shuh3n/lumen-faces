import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { ConsentDialog } from "./ConsentDialog";

function setup() {
  const onConfirm = vi.fn();
  const onCancel = vi.fn();
  render(<ConsentDialog open onConfirm={onConfirm} onCancel={onCancel} />);
  return { onConfirm, onCancel };
}

describe("ConsentDialog", () => {
  it("keeps Continue enabled but refuses to go on until the box is ticked", async () => {
    const { onConfirm } = setup();
    const next = screen.getByRole("button", { name: "Continue" });
    expect(next).toBeEnabled();
    expect(screen.queryByText("Tick the box to continue.")).not.toBeInTheDocument();
    await userEvent.click(next);
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("says what is missing next to the box and moves focus to it", async () => {
    setup();
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    const box = screen.getByRole("checkbox");
    expect(screen.getByRole("alert")).toHaveTextContent("Tick the box to continue.");
    expect(box).toHaveFocus();
    expect(box).toHaveAccessibleDescription("Tick the box to continue.");
  });

  it("clears the message once the box is ticked", async () => {
    setup();
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await userEvent.click(screen.getByRole("checkbox"));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("continues once the person confirms", async () => {
    const { onConfirm } = setup();
    await userEvent.click(screen.getByRole("checkbox", { name: /agreed to be recognized by their face/ }));
    const next = screen.getByRole("button", { name: "Continue" });
    expect(next).toBeEnabled();
    await userEvent.click(next);
    expect(onConfirm).toHaveBeenCalledOnce();
  });

  it("mentions guardians for minors and that nothing leaves the computer", () => {
    setup();
    expect(screen.getByText(/parent or guardian/)).toBeInTheDocument();
    expect(screen.getByText(/only on this computer/)).toBeInTheDocument();
  });

  it("has a single way out: Cancel, with no corner X", () => {
    setup();
    expect(screen.queryByRole("button", { name: "Close" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
  });

  it("can be cancelled", async () => {
    const { onCancel } = setup();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledOnce();
  });

  it("asks again: unticking the box blocks Continue again", async () => {
    const { onConfirm } = setup();
    const box = screen.getByRole("checkbox");
    await userEvent.click(box);
    await userEvent.click(box);
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    expect(onConfirm).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toBeInTheDocument();
  });
});
