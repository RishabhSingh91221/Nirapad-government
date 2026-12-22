/**
 * Passkey step-up. Some routes need a fresh WebAuthn assertion bound to the route
 * (crates/server authz policy, StepUp::Required). The server returns the challenge, the
 * browser signs it, and the server marks this session as stepped up for that route only.
 *
 * Not yet exercised against a live server or a real authenticator in this repository.
 */
import { apiPost } from "./client";
import { base64urlToBuffer, bufferToBase64url } from "./base64url";

type RequestOptionsJson = {
  publicKey: {
    challenge: string;
    allowCredentials?: { type: string; id: string }[];
    [key: string]: unknown;
  };
};

type StepUpStart = { ceremony: string; action: string; options: RequestOptionsJson };

export class PasskeyUnavailableError extends Error {
  constructor() {
    super("passkey_unavailable");
    this.name = "PasskeyUnavailableError";
  }
}

/** `action` is the policy spelling, for example "POST /v1/alerts/:id/approve". */
export async function runStepUp(action: string): Promise<void> {
  if (typeof navigator === "undefined" || !navigator.credentials || !("PublicKeyCredential" in window)) {
    throw new PasskeyUnavailableError();
  }
  const start = await apiPost<StepUpStart>("/v1/auth/step-up/start", { action });
  const pk = start.options.publicKey;
  const options = {
    ...pk,
    challenge: base64urlToBuffer(pk.challenge),
    allowCredentials: (pk.allowCredentials ?? []).map((c) => ({
      type: c.type as PublicKeyCredentialType,
      id: base64urlToBuffer(c.id),
    })),
  } as unknown as PublicKeyCredentialRequestOptions;

  const cred = (await navigator.credentials.get({ publicKey: options })) as PublicKeyCredential | null;
  if (!cred) throw new PasskeyUnavailableError();
  const response = cred.response as AuthenticatorAssertionResponse;

  await apiPost("/v1/auth/step-up/finish", {
    ceremony: start.ceremony,
    credential: {
      id: cred.id,
      rawId: bufferToBase64url(cred.rawId),
      type: cred.type,
      response: {
        authenticatorData: bufferToBase64url(response.authenticatorData),
        clientDataJSON: bufferToBase64url(response.clientDataJSON),
        signature: bufferToBase64url(response.signature),
        userHandle: response.userHandle ? bufferToBase64url(response.userHandle) : null,
      },
      extensions: {},
    },
  });
}
