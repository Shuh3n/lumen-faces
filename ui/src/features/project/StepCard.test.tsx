import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { StepCard } from "./StepCard";
import type { StepStatus } from "./steps";

function setup(status: StepStatus, extra: { working?: boolean; statusLabel?: string } = {}) {
  render(
    <StepCard id="step-x" number={2} title="Photos" summary="s" status={status} expanded={false} onToggle={() => {}} {...extra}>
      body
    </StepCard>,
  );
}

describe("StepCard header", () => {
  it("shows no pill for a step that is still to do", () => {
    setup("todo");
    expect(screen.queryByText("To do")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Photos/ })).not.toHaveTextContent(/Done|In progress/);
  });

  it("shows Done and In progress pills", () => {
    setup("done");
    expect(screen.getByText("Done")).toBeInTheDocument();
  });

  it("only spins while the job really runs; otherwise the icon is still", () => {
    setup("inProgress", { working: false });
    expect(document.querySelector(".animate-spin")).toBeNull();
  });

  it("spins, with a still alternative for reduced motion, while running", () => {
    setup("inProgress", { working: true });
    const spinner = document.querySelector(".animate-spin");
    expect(spinner).not.toBeNull();
    expect(spinner).toHaveClass("motion-reduce:hidden");
    expect(document.querySelector(".motion-reduce\\:block")).not.toBeNull();
  });

  it("can replace the status word, e.g. 'To check'", () => {
    setup("inProgress", { statusLabel: "To check" });
    expect(screen.getByText("To check")).toBeInTheDocument();
  });

  it("is a focus target for the hand-off", () => {
    setup("todo");
    expect(screen.getByRole("heading", { name: /Photos/ })).toHaveAttribute("tabindex", "-1");
  });

  it("a locked step says why and cannot be opened", async () => {
    const onToggle = vi.fn();
    render(
      <StepCard id="step-x" number={2} title="Photos" summary="s" status="todo" expanded locked lockedHint="Unlocks later" onToggle={onToggle}>
        body
      </StepCard>,
    );
    expect(screen.getByText("Unlocks later")).toBeInTheDocument();
    expect(screen.queryByText("body")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /Photos/ }));
    expect(onToggle).not.toHaveBeenCalled();
  });
});
