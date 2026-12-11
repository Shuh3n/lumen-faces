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
  it("keeps Continue disabled until the box is ticked", async () => {
    const { onConfirm } = setup();
    const next = screen.getByRole("button", { name: "Continue" });
    expect(next).toBeDisabled();
    expect(screen.getByRole("checkbox")).toHaveAccessibleDescription("Tick the box to continue.");
    await userEvent.click(next);
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("enables Continue and drops the hint once the box is ticked", async () => {
    setup();
    await userEvent.click(screen.getByRole("checkbox"));
    expect(screen.getByRole("button", { name: "Continue" })).toBeEnabled();
    expect(screen.queryByText("Tick the box to continue.")).not.toBeInTheDocument();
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
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    expect(onConfirm).not.toHaveBeenCalled();
  });
});
