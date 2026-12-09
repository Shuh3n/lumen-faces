import { describe, expect, it } from "vitest";

import { commandForKey, type KeyInput } from "./keymap";

const key = (k: string, extra: Partial<KeyInput> = {}): KeyInput => ({
  key: k,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  target: null,
  ...extra,
});
const ask = { choosing: false, alternatives: 2, hasFace: true };
const choose = { choosing: true, alternatives: 2, hasFace: true };

describe("review keyboard map", () => {
  it.each([["y"], ["Y"], ["Enter"]])("%s says yes", (k) => {
    expect(commandForKey(key(k), ask)).toEqual({ type: "yes" });
  });

  it("n says it is not them, and asks who when there are alternatives", () => {
    expect(commandForKey(key("n"), ask)).toEqual({ type: "not-them" });
    expect(commandForKey(key("N"), ask)).toEqual({ type: "not-them" });
  });

  it("n is 'not on the list' while choosing", () => {
    expect(commandForKey(key("n"), choose)).toEqual({ type: "nobody" });
  });

  it("s skips and u or Ctrl+Z undo, in either mode", () => {
    for (const mode of [ask, choose]) {
      expect(commandForKey(key("s"), mode)).toEqual({ type: "skip" });
      expect(commandForKey(key("u"), mode)).toEqual({ type: "undo" });
      expect(commandForKey(key("z", { ctrlKey: true }), mode)).toEqual({ type: "undo" });
      expect(commandForKey(key("z", { metaKey: true }), mode)).toEqual({ type: "undo" });
    }
  });

  it("number keys pick the alternatives that exist", () => {
    expect(commandForKey(key("1"), ask)).toEqual({ type: "pick", index: 0 });
    expect(commandForKey(key("2"), choose)).toEqual({ type: "pick", index: 1 });
    expect(commandForKey(key("3"), ask)).toBeNull();
    expect(commandForKey(key("1"), { ...ask, alternatives: 0 })).toBeNull();
  });

  it("Escape goes back while choosing and leaves otherwise", () => {
    expect(commandForKey(key("Escape"), choose)).toEqual({ type: "back" });
    expect(commandForKey(key("Escape"), ask)).toEqual({ type: "leave" });
  });

  it("does nothing without a face to answer", () => {
    for (const k of ["y", "n", "s", "1", "Enter"]) {
      expect(commandForKey(key(k), { ...ask, hasFace: false })).toBeNull();
    }
    expect(commandForKey(key("u"), { ...ask, hasFace: false })).toEqual({ type: "undo" });
  });

  it("leaves other shortcuts to the system", () => {
    expect(commandForKey(key("y", { ctrlKey: true }), ask)).toBeNull();
    expect(commandForKey(key("s", { ctrlKey: true }), ask)).toBeNull();
    expect(commandForKey(key("n", { altKey: true }), ask)).toBeNull();
    expect(commandForKey(key("q"), ask)).toBeNull();
  });

  it("lets a focused button or text field keep Enter, so nothing happens twice", () => {
    const button = document.createElement("button");
    const field = document.createElement("input");
    expect(commandForKey(key("Enter", { target: button }), ask)).toBeNull();
    expect(commandForKey(key("y", { target: field }), ask)).toBeNull();
    // Letters still work while a button has focus.
    expect(commandForKey(key("y", { target: button }), ask)).toEqual({ type: "yes" });
  });
});
