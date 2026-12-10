import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { LANG_FADE_MS } from "../lib/motion";
import i18n, { setLanguage } from ".";

const root = () => document.documentElement;

beforeEach(async () => {
  await i18n.changeLanguage("en");
  localStorage.clear();
});

afterEach(async () => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
  root().classList.remove("lang-fading", "lang-out");
  await i18n.changeLanguage("en");
});

describe("setLanguage", () => {
  it("switches at once, with no fade, when motion is not available", async () => {
    await setLanguage("es");
    expect(i18n.language).toBe("es");
    expect(root().classList.contains("lang-fading")).toBe(false);
    expect(localStorage.getItem("lumen.language")).toBe("es");
  });

  it("fades the page out, swaps the text while it is hidden, then fades it back in", async () => {
    vi.stubGlobal("matchMedia", (query: string) => ({ matches: false, media: query }));
    vi.useFakeTimers();

    const done = setLanguage("es");
    expect(root().classList.contains("lang-out")).toBe(true);
    expect(i18n.language).toBe("en");

    await vi.advanceTimersByTimeAsync(LANG_FADE_MS);
    expect(i18n.language).toBe("es");
    expect(root().classList.contains("lang-out")).toBe(true);

    await vi.advanceTimersByTimeAsync(100);
    expect(root().classList.contains("lang-out")).toBe(false);
    expect(root().classList.contains("lang-fading")).toBe(true);

    await vi.advanceTimersByTimeAsync(LANG_FADE_MS);
    await done;
    expect(root().classList.contains("lang-fading")).toBe(false);
  });

  it("still ends on the last language asked for when switched twice quickly", async () => {
    vi.stubGlobal("matchMedia", (query: string) => ({ matches: false, media: query }));
    vi.useFakeTimers();

    const first = setLanguage("es");
    await vi.advanceTimersByTimeAsync(10);
    const second = setLanguage("en");
    await vi.advanceTimersByTimeAsync(LANG_FADE_MS * 4);
    await Promise.all([first, second]);

    expect(i18n.language).toBe("en");
    expect(root().classList.contains("lang-out")).toBe(false);
    expect(root().classList.contains("lang-fading")).toBe(false);
  });
});
