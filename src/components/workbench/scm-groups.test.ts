// @vitest-environment node
import { describe, expect, test } from "vitest";
import type { GitFileStatus } from "../../domain/types";
import { gitComposerTargets, scmFileTree, scmFilesUnder, scmGroups, scmResourceLetter } from "./scm-groups";

function file(path: string, indexStatus: string, worktreeStatus: string): GitFileStatus {
  return {
    path,
    indexStatus,
    worktreeStatus,
    staged: indexStatus !== " " && indexStatus !== "?",
  };
}

describe("scmGroups", () => {
  test("puts a staged-and-modified file in both staged and changes", () => {
    const groups = scmGroups([file("src/app.ts", "M", "M")]);
    expect(groups.staged.map((item) => item.path)).toEqual(["src/app.ts"]);
    expect(groups.changes.map((item) => item.path)).toEqual(["src/app.ts"]);
    expect(groups.merge).toHaveLength(0);
    expect(groups.untracked).toHaveLength(0);
  });

  test("keeps conflicts out of the other groups", () => {
    const groups = scmGroups([
      file("src/app.ts", "U", "U"),
      file("src/both.ts", "A", "A"),
      file("src/new.ts", "A", " "),
      file("src/edit.ts", " ", "M"),
      file("notes.md", "?", "?"),
    ]);
    expect(groups.merge.map((item) => item.path)).toEqual(["src/app.ts", "src/both.ts"]);
    expect(groups.staged.map((item) => item.path)).toEqual(["src/new.ts"]);
    expect(groups.changes.map((item) => item.path)).toEqual(["notes.md", "src/edit.ts"]);
    expect(groups.untracked).toHaveLength(0);
  });

  test("keeps every porcelain conflict code in the merge group", () => {
    const groups = scmGroups([
      file("uu.ts", "U", "U"),
      file("aa.ts", "A", "A"),
      file("dd.ts", "D", "D"),
      file("au.ts", "A", "U"),
      file("ua.ts", "U", "A"),
      file("du.ts", "D", "U"),
      file("ud.ts", "U", "D"),
    ]);
    expect(groups.merge.map((item) => item.path)).toEqual([
      "aa.ts",
      "au.ts",
      "dd.ts",
      "du.ts",
      "ua.ts",
      "ud.ts",
      "uu.ts",
    ]);
    expect(groups.staged).toHaveLength(0);
    expect(groups.changes).toHaveLength(0);
  });

  test("letters follow the group side", () => {
    const both = file("src/app.ts", "A", "M");
    expect(scmResourceLetter(both, "staged")).toBe("A");
    expect(scmResourceLetter(both, "changes")).toBe("M");
    expect(scmResourceLetter(file("src/app.ts", "U", "U"), "merge")).toBe("!");
  });
});

describe("scmFileTree", () => {
  test("nests files under directories and counts them", () => {
    const tree = scmFileTree([
      file("src/a.ts", " ", "M"),
      file("src/nested/b.ts", " ", "M"),
      file("README.md", " ", "M"),
    ]);
    expect(tree.map((item) => item.kind === "dir" ? item.name : item.path)).toEqual(["src", "README.md"]);
    const src = tree[0];
    expect(src.kind).toBe("dir");
    if (src.kind === "dir") {
      expect(src.count).toBe(2);
      expect(src.children.map((item) => (item.kind === "dir" ? item.name : item.path))).toEqual([
        "nested",
        "src/a.ts",
      ]);
    }
  });

  test("folder actions include nested files and skip siblings", () => {
    const files = [
      file("src/a.ts", " ", "M"),
      file("src/nested/b.ts", " ", "M"),
      file("src-old/c.ts", " ", "M"),
      file("README.md", " ", "M"),
    ];
    expect(scmFilesUnder(files, "src").map((item) => item.path)).toEqual(["src/a.ts", "src/nested/b.ts"]);
  });
});

describe("gitComposerTargets", () => {
  test("a tree folder stays a folder even when its files are selected", () => {
    expect(gitComposerTargets(
      { kind: "dir", path: "src" },
      ["src/a.ts", "src/nested/b.ts"],
    )).toEqual([{ path: "src", isDirectory: true }]);
  });

  test("dragging one selected file brings the rest of the selection", () => {
    expect(gitComposerTargets(
      { kind: "file", path: "src/a.ts" },
      ["src/a.ts", "README.md"],
    )).toEqual([
      { path: "src/a.ts", isDirectory: false },
      { path: "README.md", isDirectory: false },
    ]);
  });
});
