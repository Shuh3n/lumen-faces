import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { EXIT_MS } from "../lib/motion";
import { AnimatedList, Reveal } from "./motion";

function enableMotion() {
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: false, media: query }));
  vi.useFakeTimers();
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe("Reveal", () => {
  it("renders nothing while hidden and its content when shown", () => {
    const { rerender } = render(<Reveal show={false}>{null}</Reveal>);
    expect(screen.queryByText("hello")).toBeNull();
    rerender(<Reveal show>hello</Reveal>);
    expect(screen.getByText("hello")).toBeInTheDocument();
  });

  it("removes content at once when motion is not available", () => {
    const { rerender } = render(<Reveal show>hello</Reveal>);
    rerender(<Reveal show={false}>{null}</Reveal>);
    expect(screen.queryByText("hello")).toBeNull();
  });

  it("keeps the old content, hidden from assistive tech, until the exit has played", () => {
    enableMotion();
    const { rerender } = render(<Reveal show>hello</Reveal>);
    rerender(<Reveal show={false}>{null}</Reveal>);
    const leaving = screen.getByText("hello", { ignore: "none" }).closest("[data-phase]");
    expect(leaving).toHaveAttribute("data-phase", "exit");
    expect(leaving).toHaveAttribute("aria-hidden", "true");
    act(() => void vi.advanceTimersByTime(EXIT_MS));
    expect(screen.queryByText("hello", { ignore: "none" })).toBeNull();
  });
});

describe("AnimatedList", () => {
  const renderItem = (name: string) => <span>{name}</span>;
  const keyOf = (name: string) => name;

  it("renders every item as a list item", () => {
    render(<AnimatedList items={["a", "b"]} keyOf={keyOf} renderItem={renderItem} gap="0.5rem" />);
    expect(screen.getAllByRole("listitem")).toHaveLength(2);
  });

  it("animates a new item in and a removed item out", () => {
    enableMotion();
    const { rerender } = render(<AnimatedList items={["a", "b"]} keyOf={keyOf} renderItem={renderItem} />);
    rerender(<AnimatedList items={["a", "c"]} keyOf={keyOf} renderItem={renderItem} />);
    expect(screen.getByText("c").closest("li")).toHaveAttribute("data-phase", "enter");
    expect(screen.getByText("b", { ignore: "none" }).closest("li")).toHaveAttribute("data-phase", "exit");
    act(() => void vi.advanceTimersByTime(EXIT_MS));
    expect(screen.queryByText("b", { ignore: "none" })).toBeNull();
  });
});
