import { ApiClientError } from "./client";
import type { MessageKey } from "../i18n";

/** Maps any thrown value to a catalogue key. Server detail text is never shown. */
export function errorKey(err: unknown): MessageKey {
  if (err instanceof ApiClientError) {
    switch (err.code) {
      case "unauthorized":
        return "error.unauthorized";
      case "forbidden":
        return "error.forbidden";
      case "mfa_required":
        return "error.mfa_required";
      case "step_up_required":
        return "error.step_up_required";
      case "not_found":
        return "error.not_found";
      case "conflict":
        return "error.conflict";
      case "bad_request":
        return "error.bad_request";
      case "unprocessable":
        return "error.unprocessable";
      case "rate_limited":
        return "error.rate_limited";
      case "unavailable":
        return "error.unavailable";
      case "internal":
        return "error.internal";
      case "network":
        return "error.network";
      default:
        return "error.unknown";
    }
  }
  if (err instanceof Error && err.name === "PasskeyUnavailableError") return "error.passkey_unavailable";
  if (err instanceof Error && err.name === "NotAllowedError") return "error.passkey_cancelled";
  return "error.unknown";
}
