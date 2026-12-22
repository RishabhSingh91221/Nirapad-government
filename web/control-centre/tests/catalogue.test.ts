import { describe, expect, it } from "vitest";
import en from "../src/i18n/en.json";
import hi from "../src/i18n/hi.json";
import { ROLE_LABEL, ROLE_ORDER } from "../src/roles";
import { interpolate } from "../src/i18n";
import { HAZARD_KEY, GEO_LEVEL_KEY, COMPONENT_KEY, CLASS_KEY } from "../src/domain";
import { INDEX_COMPONENTS, HAZARD_LEVELS, GEO_LEVELS } from "../src/domain";

const enKeys = Object.keys(en).sort();
const hiKeys = Object.keys(hi).sort();
const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("i18n catalogue", () => {
  it("has the same keys in English and Hindi", () => {
    expect(hiKeys).toEqual(enKeys);
  });

  it("keeps placeholders identical across languages", () => {
    for (const key of enKeys) {
      expect(placeholders(hi[key as keyof typeof hi]), key).toEqual(placeholders(en[key as keyof typeof en]));
    }
  });

  it("has no empty strings", () => {
    for (const key of enKeys) {
      expect(en[key as keyof typeof en].trim(), key).not.toBe("");
      expect(hi[key as keyof typeof hi].trim(), key).not.toBe("");
    }
  });

  it("covers every role label and enumerated value used by the screens", () => {
    const used = [
      ...Object.values(ROLE_LABEL),
      ...Object.values(HAZARD_KEY),
      ...Object.values(GEO_LEVEL_KEY),
      ...Object.values(COMPONENT_KEY),
      ...Object.values(CLASS_KEY),
    ];
    for (const key of used) {
      expect(enKeys, key).toContain(key);
    }
    expect(HAZARD_LEVELS).toHaveLength(4);
    expect(GEO_LEVELS).toHaveLength(5);
    expect(INDEX_COMPONENTS).toHaveLength(6);
  });

  it("fills {placeholders} and leaves unknown ones visible", () => {
    expect(interpolate("{count} passkey(s)", { count: 2 })).toBe("2 passkey(s)");
    expect(interpolate("{count} left", {})).toBe("{count} left");
  });
});

describe("roles", () => {
  it("lists the twelve server roles once each", () => {
    expect([...ROLE_ORDER].sort()).toEqual(
      [
        "admin", "alert_approver", "auditor", "citizen", "data_steward", "district_admin",
        "domain_admin", "field_officer", "geography_admin", "model_steward", "super_admin", "viewer",
      ]
    );
  });
});
