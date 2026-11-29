// @vitest-environment node
import { describe, expect, it } from "vitest";
import { maskAccountIdentifier } from "./runtime-account-mask";

describe("maskAccountIdentifier", () => {
  it("masks short values entirely", () => {
    expect(maskAccountIdentifier("abcd")).toBe("****");
  });

  it("keeps email head and tail per segment", () => {
    expect(maskAccountIdentifier("user@example.com")).toBe("****@ex…om");
  });

  it("masks long non-email identifiers", () => {
    expect(maskAccountIdentifier("sk-ant-api03-abcdef")).toBe("sk…ef");
  });
});