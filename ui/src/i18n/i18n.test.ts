import { describe, expect, it } from "vitest";

import i18n from ".";
import en from "./en.json";
import es from "./es.json";
import { resolveLanguage } from "./language";

function keysOf(value: unknown, prefix = ""): string[] {
  if (typeof value !== "object" || value === null) return [prefix];
  return Object.entries(value).flatMap(([key, child]) =>
    keysOf(child, prefix ? `${prefix}.${key}` : key),
  );
}

describe("translation files", () => {
  it("define exactly the same keys in Spanish and English", () => {
    const english = new Set(keysOf(en));
    const spanish = new Set(keysOf(es));
    expect([...english].filter((k) => !spanish.has(k))).toEqual([]);
    expect([...spanish].filter((k) => !english.has(k))).toEqual([]);
  });

  it("have no empty strings", () => {
    const empty = (tree: unknown) =>
      keysOf(tree).filter((key) => {
        const value = key.split(".").reduce<unknown>((node, part) => (node as Record<string, unknown>)[part], tree);
        return typeof value !== "string" || value.trim() === "";
      });
    expect(empty(en)).toEqual([]);
    expect(empty(es)).toEqual([]);
  });

  it("use the same interpolation variables in both languages", () => {
    const vars = (tree: unknown) =>
      Object.fromEntries(
        keysOf(tree).map((key) => {
          const text = key.split(".").reduce<unknown>((node, part) => (node as Record<string, unknown>)[part], tree) as string;
          return [key, [...text.matchAll(/{{\s*(\w+)/g)].map((m) => m[1]).sort()];
        }),
      );
    expect(vars(es)).toEqual(vars(en));
  });
});

describe("resolveLanguage", () => {
  it("honors an explicit saved choice first", () => {
    expect(resolveLanguage("en", "es-ES")).toBe("en");
    expect(resolveLanguage("es", "en-US")).toBe("es");
  });

  it("follows the system language when nothing is saved", () => {
    expect(resolveLanguage(null, "es-AR")).toBe("es");
    expect(resolveLanguage(null, "es")).toBe("es");
    expect(resolveLanguage(null, "en-GB")).toBe("en");
  });

  it("falls back to English for other languages and bad saved values", () => {
    expect(resolveLanguage(null, "fr-FR")).toBe("en");
    expect(resolveLanguage("klingon", "es-ES")).toBe("es");
    expect(resolveLanguage(null, undefined)).toBe("en");
  });
});

describe("document language", () => {
  it("keeps <html lang> in step with the active language", async () => {
    await i18n.changeLanguage("es");
    expect(document.documentElement.lang).toBe("es");
    await i18n.changeLanguage("en");
    expect(document.documentElement.lang).toBe("en");
  });
});

describe("copy rules", () => {
  const all = (tree: unknown): string[] =>
    keysOf(tree).map((key) => key.split(".").reduce<unknown>((node, part) => (node as Record<string, unknown>)[part], tree) as string);

  it("never uses Spain-only or button-jargon words in Spanish", () => {
    for (const text of all(es)) {
      expect(text).not.toMatch(/ordenador|[Pp]ulsa|No se pierde nada/);
    }
  });

  it("keeps technical words out of the review, gallery and calibration copy", () => {
    for (const tree of [en, es]) {
      const t = tree as Record<string, unknown>;
      for (const section of [t.review, t.peopleGallery, t.calibration]) {
        for (const text of all(section)) {
          expect(text).not.toMatch(/threshold|embedding|score|umbral|puntuaci[oó]n|similarity|similitud/i);
        }
      }
    }
  });

  it("never calls face data by its technical name, in either language", () => {
    for (const tree of [en, es]) {
      for (const text of all(tree)) {
        expect(text).not.toMatch(/embedding|biometr|vector/i);
      }
    }
  });

  it("states in the delete-everything copy that it cannot be undone", () => {
    expect(en.privacy.purge.irreversible).toMatch(/cannot be undone/);
    expect(es.privacy.purge.irreversible).toMatch(/no se puede deshacer/);
    expect(en.privacy.purge.checkbox).toMatch(/cannot be undone/);
    expect(es.privacy.purge.checkbox).toMatch(/no se puede deshacer/);
  });
});
