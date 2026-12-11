import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { EnrolledPerson } from "../../api";
import { PeopleStepView, type PeopleStepViewProps } from "./PeopleStepView";

const ana: EnrolledPerson = { name: "001_Ana_Perez", accepted: 4, outcome: "enrolled", feedback: [] };
const juan: EnrolledPerson = {
  name: "002_Juan_Gomez",
  accepted: 3,
  outcome: "enrolled",
  feedback: [{ file: "04.jpg", result: "tooSmall" }],
};
const mateo: EnrolledPerson = {
  name: "004_Mateo_Ruiz",
  accepted: 0,
  outcome: "noUsablePhoto",
  feedback: [
    { file: "01.jpg", result: "noFace" },
    { file: "02.jpg", result: "multipleFaces", faces: 3 },
  ],
};
const pablo: EnrolledPerson = { name: "006_Pablo_Vega", accepted: 0, outcome: "alreadyEnrolled", feedback: [] };

function setup(overrides: Partial<PeopleStepViewProps> = {}) {
  const handlers = { onChoose: vi.fn(), onNext: vi.fn(), onDismissError: vi.fn() };
  render(
    <PeopleStepView
      peopleCount={0}
      busy={false}
      enrolling={false}
      progress={null}
      results={null}
      error={null}
      {...handlers}
      {...overrides}
    />,
  );
  return handlers;
}

describe("PeopleStepView hand-off", () => {
  it("offers no next step before anyone is added", () => {
    setup();
    expect(screen.queryByRole("button", { name: /Next:/ })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Choose the people folder" })).toBeInTheDocument();
  });

  it("makes the next step the primary button once people exist, and re-adding a quiet one", async () => {
    const handlers = setup({ peopleCount: 3 });
    const next = screen.getByRole("button", { name: "Next: choose the event photos" });
    expect(next).toHaveClass("bg-primary");
    expect(screen.getByRole("button", { name: "Import another people folder" })).not.toHaveClass("bg-primary");
    await userEvent.click(next);
    expect(handlers.onNext).toHaveBeenCalledOnce();
  });

  it("hides the next step while enrolling and moves focus to the progress heading", () => {
    setup({ peopleCount: 3, enrolling: true, progress: { person: "Ana", done: 1, total: 4 } });
    expect(screen.queryByRole("button", { name: /Next:/ })).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Adding the people" })).toHaveFocus();
  });
});

describe("PeopleStepView results", () => {
  it("starts with a one-line summary", () => {
    setup({ peopleCount: 4, results: [ana, juan, mateo, pablo] });
    expect(screen.getByRole("heading", { name: "3 people added. 1 needs another photo." })).toBeInTheDocument();
  });

  it("lists only the people with problems, with plain status and fix advice", () => {
    setup({ peopleCount: 4, results: [ana, juan, mateo, pablo] });
    const problems = screen.getByText("004 Mateo Ruiz").closest("ul");
    expect(problems).not.toBeNull();
    expect(within(problems as HTMLElement).getByText("004 Mateo Ruiz")).toBeInTheDocument();
    expect(within(problems as HTMLElement).getByText("Needs a better photo")).toBeInTheDocument();
    expect(within(problems as HTMLElement).getByText(/3 faces found; each photo should show only one/)).toBeInTheDocument();
    // Ready people are not in the page until asked for, and nothing scrolls inside a box.
    expect(screen.queryByText("001 Ana Perez")).not.toBeInTheDocument();
    expect(problems?.className).not.toMatch(/max-h|overflow-y/);
  });

  it("keeps the ready people behind a collapsible", async () => {
    setup({ peopleCount: 4, results: [ana, juan, mateo, pablo] });
    await userEvent.click(screen.getByRole("button", { name: "Show the 3 people added" }));
    expect(screen.getByText("001 Ana Perez")).toBeInTheDocument();
    expect(screen.getAllByText("Added")).toHaveLength(2);
    expect(screen.getByText("Already added")).toBeInTheDocument();
  });

  it("shows only the summary and the collapsible when everyone is fine", () => {
    setup({ peopleCount: 2, results: [ana, pablo] });
    expect(screen.getByRole("heading", { name: "2 people added." })).toBeInTheDocument();
    expect(screen.queryByText(/To fix it/)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show the 2 people added" })).toBeInTheDocument();
  });
});
