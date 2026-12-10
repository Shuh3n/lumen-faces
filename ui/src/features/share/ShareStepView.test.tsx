import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { ShareStepView, type ShareStepViewProps } from "./ShareStepView";
import { defaultChoices } from "./share-logic";

function setup(overrides: Partial<ShareStepViewProps> = {}) {
  const onChoicesChange = vi.fn();
  render(
    <ShareStepView
      choices={defaultChoices("Camp")}
      onChoicesChange={onChoicesChange}
      preview={{ status: "ready", data: { people: [], photoCount: 0, toCheck: 0 } }}
      last={null}
      exportState="idle"
      progress={null}
      result={null}
      busy={false}
      error={null}
      onChoose={vi.fn()}
      onContinue={vi.fn()}
      onRetryFailed={vi.fn()}
      onPause={vi.fn()}
      onResume={vi.fn()}
      onStop={vi.fn()}
      onOpenFolder={vi.fn()}
      onNewExport={vi.fn()}
      onReview={vi.fn()}
      onDismissError={vi.fn()}
      onRetry={vi.fn()}
      {...overrides}
    />,
  );
  return { onChoicesChange };
}

describe("the unidentified folder choice", () => {
  it("is an unchecked checkbox by default, named by a real label", () => {
    setup();
    const box = screen.getByRole("checkbox", { name: "Include the “Unidentified” folder" });
    expect(box).not.toBeChecked();
    expect(document.querySelector(`label[for="${box.id}"]`)).not.toBeNull();
  });

  it("is described by its helper text", () => {
    setup();
    const box = screen.getByRole("checkbox", { name: /Unidentified/ });
    const help = box.getAttribute("aria-describedby");
    expect(help).toBeTruthy();
    expect(document.getElementById(help as string)).toHaveTextContent(
      "Photos with faces nobody recognized. They may be people who gave no reference photos or consent.",
    );
  });

  it("asks for the folder in the choices when ticked, keeping the rest", async () => {
    const { onChoicesChange } = setup();
    await userEvent.setup().click(screen.getByRole("checkbox", { name: /Unidentified/ }));
    expect(onChoicesChange).toHaveBeenCalledWith({ ...defaultChoices("Camp"), includeUnidentified: true });
  });

  it("shows as checked when the choice is on, and unticking turns it off", async () => {
    const { onChoicesChange } = setup({ choices: { ...defaultChoices("Camp"), includeUnidentified: true } });
    const box = screen.getByRole("checkbox", { name: /Unidentified/ });
    expect(box).toBeChecked();
    await userEvent.setup().click(box);
    expect(onChoicesChange).toHaveBeenCalledWith({ ...defaultChoices("Camp"), includeUnidentified: false });
  });
});
