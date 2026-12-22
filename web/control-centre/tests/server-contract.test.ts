/**
 * Cross-checks the control-centre against the server source it calls. Both checks read
 * files in this repository, so they fail if a route or policy entry is renamed.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { STEP_UP } from "../src/roles";

const repoRoot = resolve(__dirname, "../../..");
const appRs = readFileSync(resolve(repoRoot, "crates/server/src/app.rs"), "utf8");
const policyRs = readFileSync(resolve(repoRoot, "crates/server/src/authz/policy.rs"), "utf8");
const endpointsTs = readFileSync(resolve(__dirname, "../src/api/endpoints.ts"), "utf8");

const normalise = (p: string) => p.replace(/\$\{[^}]+\}/g, ":param").replace(/:\w+/g, ":param").replace(/\?.*$/, "");

function registeredRoutes(): string[] {
  return [...appRs.matchAll(/\.route\(\s*"([^"]+)"/g)].map((m) => normalise(m[1]));
}

function stepUpPolicy(): Map<string, boolean> {
  const out = new Map<string, boolean>();
  for (const chunk of policyRs.split("PolicyEntry {").slice(1)) {
    const method = /method:\s*"(\w+)"/.exec(chunk)?.[1];
    const path = /path:\s*"([^"]+)"/.exec(chunk)?.[1];
    if (!method || !path) continue;
    out.set(`${method} ${path}`, /step_up:\s*StepUp::Required/.test(chunk));
  }
  return out;
}

describe("control-centre routes exist on the server", () => {
  it("every API path called from endpoints.ts is registered in app.rs", () => {
    const routes = new Set(registeredRoutes());
    const called = [...endpointsTs.matchAll(/api(?:Get|Post)?<[^>]*>?\(\s*`([^`]+)`|apiGet[^(]*\(\s*"([^"]+)"|apiPost[^(]*\(\s*"([^"]+)"|apiPost[^(]*\(\s*`([^`]+)`|apiGet[^(]*\(\s*`([^`]+)`/g)]
      .map((m) => m[1] ?? m[2] ?? m[3] ?? m[4] ?? m[5])
      .filter(Boolean)
      .map(normalise);
    expect(called.length).toBeGreaterThan(20);
    for (const path of called) {
      expect(routes.has(path), path).toBe(true);
    }
  });
});

describe("step-up actions match the server policy", () => {
  it("every STEP_UP action is a route that requires step-up", () => {
    const policy = stepUpPolicy();
    for (const action of Object.values(STEP_UP)) {
      expect(policy.get(action), action).toBe(true);
    }
  });
});
