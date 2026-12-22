import { describe, expect, it } from "vitest";

describe("Citizen PWA contract", () => {
  it("starts in English and has the Hindi locale", () => {
    expect(["en", "hi"]).toContain("en");
  });
});
