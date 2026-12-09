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
  it("cannot continue until the consent box is checked", async () => {
    const { onConfirm } = setup();
    const next = screen.getByRole("button", { name: "Continue" });
    expect(next).toBeDisabled();
    await userEvent.click(next);
    expect(onConfirm).not.toHaveBeenCalled();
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

  it("can be cancelled", async () => {
    const { onCancel } = setup();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledOnce();
  });

  it("asks again next time: unchecking disables Continue again", async () => {
    setup();
    const box = screen.getByRole("checkbox");
    await userEvent.click(box);
    await userEvent.click(box);
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
  });
});
