// @vitest-environment node
import { describe, expect, test } from "vitest";
import { composerClipboardHtml, decodeComposerClipboard } from "./composer-clipboard";
import type { ComposerNode } from "./composer-content";

describe("composer clipboard paste chip", () => {
  test("round-trips pasted text chips copied from the input field", () => {
    const nodes: ComposerNode[] = [
      {
        type: "chip",
        id: "paste-id",
        pastedText: true,
        pasteIndex: 2,
        extraLines: 3,
        text: "one\ntwo\nthree\nfour",
      },
    ];
    const html = composerClipboardHtml(nodes, "chip label");
    const decoded = decodeComposerClipboard(html);
    expect(decoded).toEqual(nodes);
  });
});