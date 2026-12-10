import { afterEach, describe, expect, it } from "vitest";

import { defaultChoices } from "../features/share/share-logic";
import { useShareStore } from "./share-store";

afterEach(() => useShareStore.getState().reset());

describe("share store", () => {
  it("starts with nothing chosen and nobody asking for the share step", () => {
    expect(useShareStore.getState()).toMatchObject({ choices: null, requested: false });
  });

  it("'export only Ana' starts from the defaults and asks for the share step", () => {
    useShareStore.getState().exportOnly({ id: 3, name: "Ana" }, "Camp");
    expect(useShareStore.getState().choices).toEqual({ ...defaultChoices("Camp"), person: { id: 3, name: "Ana" } });
    expect(useShareStore.getState().requested).toBe(true);
  });

  it("'export only Ana' keeps what was already ticked", () => {
    useShareStore.getState().setChoices({ ...defaultChoices("Camp"), zips: true });
    useShareStore.getState().exportOnly({ id: 3, name: "Ana" }, "Camp");
    expect(useShareStore.getState().choices).toMatchObject({ zips: true, person: { id: 3 } });
  });

  it("the request is answered once, so coming back to the home later does not repeat it", () => {
    useShareStore.getState().exportOnly({ id: 3, name: "Ana" }, "Camp");
    useShareStore.getState().consumeRequest();
    expect(useShareStore.getState().requested).toBe(false);
    expect(useShareStore.getState().choices?.person?.id).toBe(3);
  });

  it("is cleared when the project closes", () => {
    useShareStore.getState().exportOnly({ id: 3, name: "Ana" }, "Camp");
    useShareStore.getState().reset();
    expect(useShareStore.getState()).toMatchObject({ choices: null, requested: false });
  });
});
