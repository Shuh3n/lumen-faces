import { describe, expect, it } from "vitest";

import type { ExportFinished, ExportOptionsDto, LastExportDto } from "../../api";
import {
  choicesFromOptions,
  defaultChoices,
  describePreview,
  exportPercent,
  folderName,
  hasSomethingToMake,
  lastDoneCard,
  outcomeOf,
  summarizeFailures,
  toOptions,
  unfinishedCard,
} from "./share-logic";

const counts = { pending: 0, done: 10, failed: 0, total: 10 };

function last(overrides: Partial<LastExportDto> = {}): LastExportDto {
  return {
    outDir: "D:\\Fotos\\Camp 2026",
    options: toOptions(defaultChoices("Camp")),
    counts,
    unfinished: false,
    folderExists: true,
    ...overrides,
  };
}

describe("choices", () => {
  it("start with a folder per person and the project name as the event", () => {
    expect(defaultChoices("Camp 2026")).toEqual({
      folders: true,
      collages: false,
      zips: false,
      layout: "a4",
      splitZips: false,
      eventName: "Camp 2026",
      person: null,
      includeUnidentified: false,
    });
  });

  it("need at least one thing to make", () => {
    expect(hasSomethingToMake(defaultChoices("x"))).toBe(true);
    expect(hasSomethingToMake({ folders: false, collages: false, zips: false })).toBe(false);
    expect(hasSomethingToMake({ folders: false, collages: false, zips: true })).toBe(true);
  });
});

describe("toOptions", () => {
  it("tells the backend the language of the screen, for the folders of the people nobody named", () => {
    expect(toOptions(defaultChoices("Camp"), "es").language).toBe("es");
    expect(toOptions(defaultChoices("Camp"), "en-US").language).toBe("en-US");
    expect("language" in toOptions(defaultChoices("Camp"))).toBe(false);
  });

  it("sends what is ticked and the person, if one was chosen", () => {
    const options = toOptions({
      ...defaultChoices("Camp"),
      collages: true,
      layout: "phone",
      person: { id: 7, name: "Ana" },
    });
    expect(options).toEqual<ExportOptionsDto>({
      folders: true,
      collages: true,
      zips: false,
      collageLayout: "phone",
      splitZips: false,
      personId: 7,
      eventName: "Camp",
      includeUnidentified: false,
    });
  });

  it("drops what does not apply: splitting without zips, an event name without collages", () => {
    const options = toOptions({ ...defaultChoices("Camp"), splitZips: true, eventName: "  Camp  " });
    expect(options.splitZips).toBe(false);
    expect(options.eventName).toBe("");
    expect(toOptions({ ...defaultChoices("Camp"), collages: true, eventName: "  Camp  " }).eventName).toBe("Camp");
    expect(toOptions({ ...defaultChoices("Camp"), zips: true, splitZips: true }).splitZips).toBe(true);
  });

  it("never includes the unidentified folder unless it was ticked", () => {
    expect(defaultChoices("Camp").includeUnidentified).toBe(false);
    expect(toOptions(defaultChoices("Camp")).includeUnidentified).toBe(false);
    expect(toOptions({ ...defaultChoices("Camp"), includeUnidentified: true }).includeUnidentified).toBe(true);
  });

  it("remembers the unidentified choice of the last export, and reads an old one as off", () => {
    const on = toOptions({ ...defaultChoices("Camp"), includeUnidentified: true });
    expect(choicesFromOptions(on, "Camp").includeUnidentified).toBe(true);
    const { includeUnidentified: _omitted, ...old } = on;
    expect(choicesFromOptions(old, "Camp").includeUnidentified).toBe(false);
  });

  it("sends nobody in particular when exporting everyone", () => {
    expect(toOptions(defaultChoices("Camp")).personId).toBeNull();
  });

  it("round-trips through the choices of the last export", () => {
    const options = toOptions({ ...defaultChoices("Camp"), zips: true, splitZips: true, collages: true, layout: "phone" });
    const back = choicesFromOptions(options, "Camp");
    expect(toOptions(back)).toEqual(options);
    expect(back.person).toBeNull();
  });

  it("falls back to the project name when the last export printed no event name", () => {
    const options = toOptions(defaultChoices("Camp"));
    expect(choicesFromOptions(options, "Camp 2026").eventName).toBe("Camp 2026");
  });
});

describe("describePreview", () => {
  const people = (n: number) =>
    Array.from({ length: n }, (_, i) => ({ personId: i + 1, name: `P${i + 1}`, photoCount: 5 }));

  it("says how many people and photos will be prepared", () => {
    expect(describePreview({ people: people(48), photoCount: 1230 }, null)).toEqual({
      kind: "people",
      people: 48,
      photos: 1230,
      unnamed: 0,
      unidentifiedPhotos: 0,
    });
  });

  it("counts unnamed people and the unidentified folder apart from the people on the list", () => {
    const preview = {
      people: [
        ...people(3),
        { personId: -2, name: "Persona A", photoCount: 9 },
        { personId: -3, name: "Persona B", photoCount: 5 },
        { personId: -1, name: "Sin identificar", photoCount: 17 },
      ],
      photoCount: 15 + 9 + 5 + 17,
    };
    expect(describePreview(preview, null)).toEqual({
      kind: "people",
      people: 3,
      photos: 46,
      unnamed: 2,
      unidentifiedPhotos: 17,
    });
  });

  it("names the person when only one is exported", () => {
    expect(describePreview({ people: people(1), photoCount: 31 }, { id: 1, name: "Ana" })).toEqual({
      kind: "person",
      name: "Ana",
      photos: 31,
    });
  });

  it("says there is nothing yet, for everyone or for one person", () => {
    expect(describePreview({ people: [], photoCount: 0 }, null)).toEqual({ kind: "none", name: null });
    expect(describePreview({ people: [], photoCount: 0 }, { id: 1, name: "Ana" })).toEqual({
      kind: "none",
      name: "Ana",
    });
  });
});

describe("folderName", () => {
  it("takes the last folder of a Windows or Unix path", () => {
    expect(folderName("D:\\Fotos\\Camp 2026")).toBe("Camp 2026");
    expect(folderName("D:\\Fotos\\Camp 2026\\")).toBe("Camp 2026");
    expect(folderName("/home/ana/Camp")).toBe("Camp");
    expect(folderName("E:\\")).toBe("E:");
  });
});

describe("unfinishedCard", () => {
  it("offers to continue only when the export did not finish", () => {
    expect(unfinishedCard(null)).toBeNull();
    expect(unfinishedCard(undefined)).toBeNull();
    expect(unfinishedCard(last())).toBeNull();
  });

  it("says how much is left and where", () => {
    const card = unfinishedCard(last({ unfinished: true, counts: { pending: 4, done: 6, failed: 0, total: 10 } }));
    expect(card).toEqual({
      outDir: "D:\\Fotos\\Camp 2026",
      folder: "Camp 2026",
      remaining: 4,
      total: 10,
      canContinue: true,
    });
  });

  it("cannot continue while the destination is gone (an unplugged USB drive)", () => {
    const card = unfinishedCard(last({ unfinished: true, folderExists: false }));
    expect(card?.canContinue).toBe(false);
  });
});

describe("lastDoneCard", () => {
  it("remembers a finished export so its folder can be opened again", () => {
    expect(lastDoneCard(last())).toEqual({ outDir: "D:\\Fotos\\Camp 2026", folder: "Camp 2026", files: 10, canOpen: true });
    expect(lastDoneCard(last({ folderExists: false }))?.canOpen).toBe(false);
  });

  it("does not show a finished card for an unfinished export or for none", () => {
    expect(lastDoneCard(last({ unfinished: true }))).toBeNull();
    expect(lastDoneCard(null)).toBeNull();
  });
});

describe("exportPercent", () => {
  it("rounds down so 100% only shows when everything is made", () => {
    expect(exportPercent(null)).toBeNull();
    expect(exportPercent({ done: 0, total: 0 })).toBe(0);
    expect(exportPercent({ done: 199, total: 200 })).toBe(99);
    expect(exportPercent({ done: 200, total: 200 })).toBe(100);
  });
});

describe("summarizeFailures", () => {
  const result = (failures: ExportFinished["failures"], failed: number): Pick<ExportFinished, "counts" | "failures"> => ({
    counts: { pending: 0, done: 5, failed, total: 5 + failed },
    failures,
  });

  it("lists the groups, one piece of advice per reason, and what the list leaves out", () => {
    const summary = summarizeFailures(
      result(
        [
          { personName: "Ana", kind: "file", reason: "originalMissing", count: 3 },
          { personName: "Ana", kind: "collage", reason: "photoUnreadable", count: 1 },
          { personName: "Juan", kind: "file", reason: "originalMissing", count: 2 },
        ],
        9,
      ),
    );
    expect(summary.groups).toHaveLength(3);
    expect(summary.reasons).toEqual(["originalMissing", "photoUnreadable"]);
    expect(summary.hidden).toBe(3);
  });

  it("has nothing to say when nothing failed", () => {
    expect(summarizeFailures(result([], 0))).toEqual({ groups: [], hidden: 0, reasons: [] });
  });
});

describe("outcomeOf", () => {
  const base = { stopped: false, counts };
  it("tells apart complete, with problems, stopped and empty", () => {
    expect(outcomeOf(base)).toBe("complete");
    expect(outcomeOf({ ...base, counts: { ...counts, failed: 2 } })).toBe("withProblems");
    expect(outcomeOf({ ...base, stopped: true })).toBe("stopped");
    expect(outcomeOf({ ...base, counts: { pending: 0, done: 0, failed: 0, total: 0 } })).toBe("nothing");
  });
});
