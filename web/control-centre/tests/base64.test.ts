import { describe, expect, it } from "vitest";
import { base64urlToBuffer, bufferToBase64, bufferToBase64url } from "../src/api/base64url";

const bytes = (...v: number[]) => new Uint8Array(v).buffer;

describe("base64url helpers", () => {
  it("round-trips arbitrary bytes", () => {
    const input = bytes(0, 1, 2, 250, 251, 252, 253, 254, 255, 63, 62);
    const encoded = bufferToBase64url(input);
    expect(encoded).not.toMatch(/[+/=]/);
    expect(new Uint8Array(base64urlToBuffer(encoded))).toEqual(new Uint8Array(input));
  });

  it("uses url-safe alphabet without padding", () => {
    // 0xfb 0xff encodes to "+/" in standard base64 and "-_" in base64url.
    expect(bufferToBase64url(bytes(0xfb, 0xff))).toBe("-_8");
  });

  it("matches standard base64 for upload content", () => {
    const text = new TextEncoder().encode("district,rainfall\nA,12.5\n");
    expect(bufferToBase64(text.buffer)).toBe(Buffer.from(text).toString("base64"));
  });
});
