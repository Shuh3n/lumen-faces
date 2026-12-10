import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { RecoveryNotice } from "./RecoveryNotice";

describe("RecoveryNotice", () => {
  it("says which backup was used, that the latest work may be missing, and is not an alarm", () => {
    // 2026-03-04 12:00 UTC: far from a day boundary in any time zone.
    render(<RecoveryNotice restoredAt={1_772_625_600} onDismiss={() => {}} />);
    const notice = screen.getByText(/repaired the project with the safety copy from March 4, 2026/);
    expect(notice).toHaveTextContent("Whatever you did most recently may be missing.");
    expect(notice.closest('[role="status"]')).not.toBeNull();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("still makes sense when the date of the copy is unknown", () => {
    render(<RecoveryNotice restoredAt={null} onDismiss={() => {}} />);
    expect(screen.getByText(/repaired the project with a safety copy/)).toBeInTheDocument();
  });

  it("is dismissed with one button", async () => {
    const onDismiss = vi.fn();
    render(<RecoveryNotice restoredAt={null} onDismiss={onDismiss} />);
    await userEvent.click(screen.getByRole("button", { name: "Got it" }));
    expect(onDismiss).toHaveBeenCalledOnce();
  });
});
