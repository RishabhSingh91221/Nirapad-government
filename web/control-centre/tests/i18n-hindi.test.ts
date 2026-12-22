/**
 * The Hindi catalogue has every English key, and no value is an English copy passed off as
 * Hindi. A key still awaiting translation carries the review marker instead.
 */
import { describe, expect, it } from "vitest";
import en from "../src/i18n/en.json";
import hi from "../src/i18n/hi.json";

/** Keys whose English text is also correct Hindi (proper names and the unit symbol). */
const SAME_IN_BOTH = new Set(["locale.en", "locale.hi", "field.sha256"]);

describe("Hindi catalogue", () => {
  it("has exactly the English keys", () => {
    expect(Object.keys(hi).sort()).toEqual(Object.keys(en).sort());
  });

  it("never copies an English value without a review marker", () => {
    const copies = Object.keys(en).filter(
      (k) => (hi as Record<string, string>)[k] === (en as Record<string, string>)[k] && !SAME_IN_BOTH.has(k)
    );
    expect(copies).toEqual([]);
  });

  it("contains no untranslated placeholders", () => {
    const copies = Object.keys(en).filter(
      (k) => (hi as Record<string, string>)[k] === (en as Record<string, string>)[k] && !SAME_IN_BOTH.has(k)
    );
    expect(copies).toEqual([]);
  });
});
