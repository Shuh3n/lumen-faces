import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { CalibrationCardView, type CalibrationCardViewProps } from "./CalibrationCard";

const base: CalibrationCardViewProps = {
  state: { kind: "ready", change: "stricter", customized: false },
  working: false,
  busy: false,
  done: null,
  error: null,
  onApply: () => {},
  onRestore: () => {},
  onDismissError: () => {},
};

describe("CalibrationCardView", () => {
  it("only hints how many more answers are needed", () => {
    render(<CalibrationCardView {...base} state={{ kind: "need-more", count: 7 }} />);
    expect(screen.getByText(/7/)).toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });

  it("offers to apply a suggestion and, once adjusted, to restore", async () => {
    const onApply = vi.fn();
    const onRestore = vi.fn();
    const user = userEvent.setup();
    render(<CalibrationCardView {...base} state={{ kind: "ready", change: "looser", customized: true }} onApply={onApply} onRestore={onRestore} />);
    await user.click(screen.getByRole("button", { name: /Adjust now/ }));
    await user.click(screen.getByRole("button", { name: /standard way/ }));
    expect(onApply).toHaveBeenCalledTimes(1);
    expect(onRestore).toHaveBeenCalledTimes(1);
  });

  it("disables the buttons while sorting again or while another job runs", () => {
    const { rerender } = render(<CalibrationCardView {...base} working />);
    expect(screen.getByRole("status")).toBeInTheDocument();
    for (const b of screen.getAllByRole("button")) expect(b).toBeDisabled();
    rerender(<CalibrationCardView {...base} busy busyJob="process" />);
    for (const b of screen.getAllByRole("button")) expect(b).toBeDisabled();
  });
});
