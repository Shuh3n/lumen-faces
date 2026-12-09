import { describe, expect, it } from "vitest";

import { engineOptionsFor } from "./settings-store";

describe("engineOptionsFor", () => {
  it("passes no options for Automatic so the app decides", () => {
    expect(engineOptionsFor("auto")).toBeNull();
  });

  it("passes the chosen engine and leaves the recognizer to the app", () => {
    expect(engineOptionsFor("cpu")).toEqual({ ep: "cpu", recognizer: null });
    expect(engineOptionsFor("dml")).toEqual({ ep: "dml", recognizer: null });
  });
});
