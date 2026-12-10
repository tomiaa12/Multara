import { describe, expect, test } from "vitest";
import { composerDraftText, readComposerDraft, sealComposerDraft, writeComposerDraft } from "./composer-drafts";

describe("composer drafts", () => {
  test("keeps the longer text when a sealed key is written shorter", () => {
    const key = `seal-${crypto.randomUUID()}`;
    writeComposerDraft(key, [{ type: "text", value: "完整的一句话" }]);
    sealComposerDraft(key);
    writeComposerDraft(key, [{ type: "text", value: "完整" }]);
    expect(composerDraftText(readComposerDraft(key))).toBe("完整的一句话");
  });

  test("stores a shorter text when the key is not sealed", () => {
    const key = `open-${crypto.randomUUID()}`;
    writeComposerDraft(key, [{ type: "text", value: "完整的一句话" }]);
    writeComposerDraft(key, [{ type: "text", value: "完整" }]);
    expect(composerDraftText(readComposerDraft(key))).toBe("完整");
  });
});