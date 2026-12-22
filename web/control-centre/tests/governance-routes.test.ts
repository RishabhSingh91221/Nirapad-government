/**
 * Every control in the change, kill switch, source and metadata screens reaches the server
 * through one of these wrappers, so this test pins each one to its HTTP method and route.
 * A screen cannot reach the server any other way (see src/api/governance.ts).
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { changesApi, ingestApi, killSwitchApi } from "../src/api/governance";
import { setCsrfToken } from "../src/api/client";
import { STEP_UP } from "../src/roles";

function ok(body: unknown = {}): Response {
  return new Response(JSON.stringify(body), { status: 200, headers: { "Content-Type": "application/json" } });
}

type Call = { method: string; path: string; body: unknown };

function recordCalls(): Call[] {
  const calls: Call[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init: RequestInit) => {
      calls.push({
        method: init.method ?? "GET",
        path,
        body: init.body === undefined ? undefined : JSON.parse(String(init.body)),
      });
      return ok({ id: 1, change: {}, stops: [], sources: [], terms: [], edges: [], status: "recorded" });
    })
  );
  return calls;
}

afterEach(() => {
  setCsrfToken(null);
  vi.unstubAllGlobals();
});

describe("change request controls", () => {
  it("each action posts to its own route", async () => {
    const calls = recordCalls();
    await changesApi.propose("high", 14);
    await changesApi.get(7);
    await changesApi.approve(7);
    await changesApi.reject(7);
    await changesApi.schedule(7, 1_800_000_500);
    await changesApi.apply(7);
    await changesApi.verify(7, false);
    await changesApi.rollback(7);
    expect(calls).toEqual([
      { method: "POST", path: "/v1/changes", body: { risk: "high", window_days: 14 } },
      { method: "GET", path: "/v1/changes/7", body: undefined },
      { method: "POST", path: "/v1/changes/7/approve", body: undefined },
      { method: "POST", path: "/v1/changes/7/reject", body: undefined },
      { method: "POST", path: "/v1/changes/7/schedule", body: { at: 1_800_000_500 } },
      { method: "POST", path: "/v1/changes/7/apply", body: undefined },
      { method: "POST", path: "/v1/changes/7/verify", body: { ok: false } },
      { method: "POST", path: "/v1/changes/7/rollback", body: undefined },
    ]);
  });

  it("the step-up actions named in the screens match the server policy spelling", () => {
    expect(STEP_UP.changeApprove).toBe("POST /v1/changes/:id/approve");
    expect(STEP_UP.changeApply).toBe("POST /v1/changes/:id/apply");
    expect(STEP_UP.changeRollback).toBe("POST /v1/changes/:id/rollback");
    expect(STEP_UP.killEngage).toBe("POST /v1/killswitch");
    expect(STEP_UP.killLift).toBe("POST /v1/killswitch/:id/lift");
  });
});

describe("kill switch controls", () => {
  it("engage and lift post to the kill switch routes", async () => {
    const calls = recordCalls();
    await killSwitchApi.list();
    await killSwitchApi.engage({ scope: "global", reason: "incident review" });
    await killSwitchApi.engage({ scope: "unit", id: 12, reason: "bad feed" });
    await killSwitchApi.lift(3);
    expect(calls).toEqual([
      { method: "GET", path: "/v1/killswitch", body: undefined },
      { method: "POST", path: "/v1/killswitch", body: { scope: "global", reason: "incident review" } },
      { method: "POST", path: "/v1/killswitch", body: { scope: "unit", id: 12, reason: "bad feed" } },
      { method: "POST", path: "/v1/killswitch/3/lift", body: undefined },
    ]);
  });
});

describe("ingest and metadata controls", () => {
  it("sources and metadata use the routes the server registers", async () => {
    const calls = recordCalls();
    await ingestApi.sources();
    await ingestApi.registerSource({ code: "imd-rain", kind: "rainfall", stale_after_secs: 3600 });
    await ingestApi.reportOutcome(4, "failure", "timeout");
    await ingestApi.terms();
    await ingestApi.addTerm({ code: "flood", label: "Flood", required_fields: [] });
    await ingestApi.dependencies();
    await ingestApi.addDependency("rain_daily", "flood_risk");
    expect(calls.map((c) => `${c.method} ${c.path}`)).toEqual([
      "GET /v1/sources",
      "POST /v1/sources",
      "POST /v1/sources/4/outcome",
      "GET /v1/ontology/terms",
      "POST /v1/ontology/terms",
      "GET /v1/datasets/dependencies",
      "POST /v1/datasets/dependencies",
    ]);
    expect(calls[2]?.body).toEqual({ outcome: "failure", detail: "timeout" });
    expect(calls[6]?.body).toEqual({ upstream: "rain_daily", downstream: "flood_risk" });
  });
});
