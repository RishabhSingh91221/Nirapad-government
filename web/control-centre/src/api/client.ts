/**
 * Minimal API client for the NIRAPAD server.
 *
 * Browsers hold an HttpOnly session cookie. Every unsafe method must also send the
 * CSRF token issued at sign-in (header x-csrf-token); the server rejects a mismatch.
 * Error bodies are {code, detail}. `detail` is English server text and is never shown
 * to users: the UI maps `code` to the i18n catalogue instead.
 */

export type ApiErrorBody = { code: string; detail?: string };

export class ApiClientError extends Error {
  readonly status: number;
  readonly code: string;
  readonly detail?: string;

  constructor(status: number, code: string, detail?: string) {
    super(code);
    this.name = "ApiClientError";
    this.status = status;
    this.code = code;
    this.detail = detail;
  }
}

let csrfToken: string | null = null;

export function setCsrfToken(token: string | null): void {
  csrfToken = token;
}

export async function apiRequest<T>(
  method: "GET" | "POST",
  path: string,
  body?: unknown
): Promise<T> {
  const headers: Record<string, string> = { Accept: "application/json" };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (method !== "GET" && csrfToken) headers["x-csrf-token"] = csrfToken;

  let res: Response;
  try {
    res = await fetch(path, {
      method,
      headers,
      credentials: "same-origin",
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiClientError(0, "network");
  }

  if (!res.ok) {
    let parsed: Partial<ApiErrorBody> = {};
    try {
      parsed = (await res.json()) as Partial<ApiErrorBody>;
    } catch {
      /* body was not JSON; keep the generic code */
    }
    throw new ApiClientError(res.status, parsed.code ?? "unknown", parsed.detail);
  }
  return (await res.json()) as T;
}

export const apiGet = <T,>(path: string) => apiRequest<T>("GET", path);
export const apiPost = <T,>(path: string, body?: unknown) => apiRequest<T>("POST", path, body);
