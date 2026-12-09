import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { ApiError } from "../api";
import { toUserError } from "../lib/errors";
import { ErrorBanner } from "./error-banner";

describe("ErrorBanner", () => {
  it("shows the plain message and never the technical code", () => {
    render(
      <ErrorBanner error={{ code: "folder_not_found", message: "That folder can't be found." }} />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("That folder can't be found.");
    expect(screen.queryByText(/folder_not_found/)).not.toBeInTheDocument();
  });

  it("explains a busy backend in the app's own words", () => {
    render(<ErrorBanner error={{ code: "busy", message: "Another job is running." }} />);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Wait until the current task finishes, then try again.",
    );
  });

  it("falls back to a generic sentence when there is no message", () => {
    render(<ErrorBanner error={{ code: "unknown", message: "" }} />);
    expect(screen.getByRole("alert")).toHaveTextContent("Something went wrong. Please try again.");
  });

  it("offers one action button that runs the action", async () => {
    const onAction = vi.fn();
    render(
      <ErrorBanner
        error={{ code: "files", message: "A file could not be read." }}
        actionLabel="Try again"
        onAction={onAction}
      />,
    );
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(onAction).toHaveBeenCalledOnce();
  });
});

describe("toUserError", () => {
  it("keeps the code and message of an ApiError", () => {
    expect(toUserError(new ApiError({ code: "busy", message: "m" }))).toEqual({
      code: "busy",
      message: "m",
    });
  });

  it("turns anything else into an empty-message error so the generic text is used", () => {
    expect(toUserError(new Error("stack trace here"))).toEqual({ code: "unknown", message: "" });
    expect(toUserError("boom")).toEqual({ code: "unknown", message: "" });
  });
});
