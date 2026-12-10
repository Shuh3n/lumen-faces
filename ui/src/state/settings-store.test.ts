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

describe("engineOptionsFor with low-power mode", () => {
  it("stays null when Automatic and low power is off", () => {
    expect(engineOptionsFor("auto", false)).toBeNull();
  });

  it("sends only lowPower for Automatic so the app still picks the engine", () => {
    expect(engineOptionsFor("auto", true)).toEqual({ ep: null, recognizer: null, lowPower: true });
  });

  it("combines the chosen engine with low power", () => {
    expect(engineOptionsFor("cpu", true)).toEqual({ ep: "cpu", recognizer: null, lowPower: true });
  });
});

describe("settings store low power", () => {
  it("is off by default, toggles and is persisted next to the engine", async () => {
    const { useSettingsStore } = await import("./settings-store");
    expect(useSettingsStore.getState().lowPower).toBe(false);
    useSettingsStore.getState().setLowPower(true);
    expect(useSettingsStore.getState().lowPower).toBe(true);
    expect(JSON.parse(localStorage.getItem("lumen.settings") ?? "{}").state).toMatchObject({ lowPower: true });
    useSettingsStore.getState().setLowPower(false);
  });
});
