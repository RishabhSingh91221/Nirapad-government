import { afterEach, describe, expect, it, vi } from "vitest";
import { apiGet, apiPost, ApiClientError, setCsrfToken } from "../src/api/client";
import { errorKey } from "../src/api/errors";

function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
}

afterEach(() => {
  setCsrfToken(null);
  vi.unstubAllGlobals();
});

describe("apiRequest", () => {
  it("sends the CSRF token on unsafe methods only", async () => {
    const fetchMock = vi.fn(async () => jsonResponse(200, { ok: true }));
    vi.stubGlobal("fetch", fetchMock);
    setCsrfToken("csrf-123");

    await apiGet("/v1/index/current");
    await apiPost("/v1/index/compute", { scores: [] });

    const [, getInit] = fetchMock.mock.calls[0] as unknown as [string, RequestInit];
    const [, postInit] = fetchMock.mock.calls[1] as unknown as [string, RequestInit];
    expect((getInit.headers as Record<string, string>)["x-csrf-token"]).toBeUndefined();
    expect((postInit.headers as Record<string, string>)["x-csrf-token"]).toBe("csrf-123");
    expect(postInit.credentials).toBe("same-origin");
    expect(postInit.body).toBe(JSON.stringify({ scores: [] }));
  });

  it("omits the CSRF header when no session token is held", async () => {
    const fetchMock = vi.fn(async () => jsonResponse(200, {}));
    vi.stubGlobal("fetch", fetchMock);
    await apiPost("/v1/auth/logout");
    const [, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit];
    expect((init.headers as Record<string, string>)["x-csrf-token"]).toBeUndefined();
  });

  it("maps the server {code, detail} envelope to ApiClientError", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => jsonResponse(403, { code: "step_up_required", detail: "x" })));
    const err = await apiGet("/v1/alerts/1").catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiClientError);
    expect((err as ApiClientError).status).toBe(403);
    expect((err as ApiClientError).code).toBe("step_up_required");
    expect(errorKey(err)).toBe("error.step_up_required");
  });

  it("keeps a generic code when the error body is not JSON", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response("<html>", { status: 502 })));
    const err = await apiGet("/v1/index/current").catch((e: unknown) => e);
    expect((err as ApiClientError).code).toBe("unknown");
    expect(errorKey(err)).toBe("error.unknown");
  });

  it("reports a transport failure as the network error", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => {
      throw new TypeError("fetch failed");
    }));
    const err = await apiGet("/health/live").catch((e: unknown) => e);
    expect(errorKey(err)).toBe("error.network");
  });
});
