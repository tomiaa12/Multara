// @vitest-environment node
import { describe, expect, it } from "vitest";
import {
  finalizeCommitDiffFile,
  isCommitDiffTooLarge,
  MULTI_DIFF_MAX_CHARS,
  MULTI_DIFF_MAX_LINES,
  stubCommitDiffFile,
  trimCommitDiffFiles,
  type CommitDiffFile,
} from "./commit-multi-diff-load";

function loadedFile(path: string, text = "ok"): CommitDiffFile {
  return {
    path,
    status: "M",
    original: text,
    modified: text,
    language: "plaintext",
    binary: false,
    loaded: true,
  };
}

describe("commit multi-diff load", () => {
  it("stubs unread files and marks media as binary without reading", () => {
    expect(stubCommitDiffFile({ path: "src/a.ts", status: "M" })).toMatchObject({
      path: "src/a.ts",
      loaded: false,
      binary: false,
    });
    expect(stubCommitDiffFile({ path: "logo.png", status: "A" })).toMatchObject({
      loaded: true,
      binary: true,
    });
  });

  it("drops oversized lockfile bodies instead of keeping them for Monaco", () => {
    const huge = "x".repeat(MULTI_DIFF_MAX_CHARS + 1);
    expect(isCommitDiffTooLarge(huge, "a")).toBe(true);
    const manyLines = Array.from({ length: MULTI_DIFF_MAX_LINES + 2 }, () => "line").join("\n");
    expect(isCommitDiffTooLarge(manyLines, "a")).toBe(true);
    const stub = stubCommitDiffFile({ path: "yarn.lock", status: "M" });
    expect(finalizeCommitDiffFile(stub, {
      original: huge,
      modified: huge,
      language: "plaintext",
      binary: false,
    })).toMatchObject({
      loaded: true,
      tooLarge: true,
      original: "",
      modified: "",
    });
  });

  it("unloads offscreen bodies once the retain cap is exceeded", () => {
    const files = Array.from({ length: 20 }, (_, index) => loadedFile(`f${index}.ts`));
    const trimmed = trimCommitDiffFiles(files, ["f0.ts", "f1.ts"], 16);
    const stillLoaded = trimmed.filter((file) => file.loaded && file.original);
    expect(stillLoaded.length).toBe(16);
    expect(trimmed[0]?.original).toBe("ok");
    expect(trimmed[1]?.original).toBe("ok");
    expect(trimmed[2]?.loaded).toBe(false);
    expect(trimmed[2]?.original).toBe("");
    expect(trimmed.filter((file) => file.loaded === false).length).toBe(4);
  });
});
