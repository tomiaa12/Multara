import { beforeEach, describe, expect, it } from "vitest";
import { applyLanguageSetting } from "../../i18n";
import {
  folderGitStatus,
  gitStatusClass,
  gitStatusLetter,
  gitStatusLetterFor,
  gitStatusTitle,
  mergeConflictStrike,
  mergeConflictTitle,
} from "./tree-git-status";

beforeEach(() => {
  applyLanguageSetting("zh-CN");
});

describe("gitStatusLetter", () => {
  it("maps untracked to U", () => {
    expect(gitStatusLetter({ worktreeStatus: "?", indexStatus: "?" })).toBe("U");
  });

  it("maps porcelain unmerged U to conflict !", () => {
    expect(gitStatusLetter({ worktreeStatus: "U", indexStatus: "U" })).toBe("!");
    expect(gitStatusLetter({ worktreeStatus: "U", indexStatus: "A" })).toBe("!");
  });

  it("maps both-added and both-deleted unmerged states to !", () => {
    expect(gitStatusLetter({ worktreeStatus: "A", indexStatus: "A" })).toBe("!");
    expect(gitStatusLetter({ worktreeStatus: "D", indexStatus: "D" })).toBe("!");
  });

  it("keeps added, deleted, renamed and modified", () => {
    expect(gitStatusLetter({ worktreeStatus: " ", indexStatus: "A" })).toBe("A");
    expect(gitStatusLetter({ worktreeStatus: "D", indexStatus: " " })).toBe("D");
    expect(gitStatusLetter({ worktreeStatus: " ", indexStatus: "R" })).toBe("R");
    expect(gitStatusLetter({ worktreeStatus: "M", indexStatus: " " })).toBe("M");
  });

  it("maps git copied C to added", () => {
    expect(gitStatusLetter({ worktreeStatus: " ", indexStatus: "C" })).toBe("A");
  });

  it("prefers worktree status over index when not conflicted", () => {
    expect(gitStatusLetter({ worktreeStatus: "M", indexStatus: "A" })).toBe("M");
  });

  it("splits a staged-and-modified file by list", () => {
    const status = { indexStatus: "A", worktreeStatus: "M" };
    expect(gitStatusLetterFor(status, "index")).toBe("A");
    expect(gitStatusLetterFor(status, "worktree")).toBe("M");
    expect(gitStatusLetterFor({ indexStatus: "M", worktreeStatus: "M" }, "index")).toBe("M");
    expect(gitStatusLetterFor({ indexStatus: "M", worktreeStatus: "M" }, "worktree")).toBe("M");
  });
});

describe("gitStatusClass and title", () => {
  it("covers every displayed letter", () => {
    expect(gitStatusClass("M")).toBe("git-modified");
    expect(gitStatusClass("U")).toBe("git-untracked");
    expect(gitStatusClass("A")).toBe("git-added");
    expect(gitStatusClass("D")).toBe("git-deleted");
    expect(gitStatusClass("R")).toBe("git-renamed");
    expect(gitStatusClass("!")).toBe("git-conflict");
    expect(gitStatusClass("C")).toBe("git-conflict");
    expect(gitStatusTitle("M")).toBe("修改");
    expect(gitStatusTitle("U")).toBe("未跟踪");
    expect(gitStatusTitle("A")).toBe("新增");
    expect(gitStatusTitle("D")).toBe("删除");
    expect(gitStatusTitle("R")).toBe("重命名");
    expect(gitStatusTitle("!")).toBe("冲突");
    expect(gitStatusTitle("C")).toBe("冲突");
  });

  it("names each merge conflict and strikes only deletions", () => {
    expect(mergeConflictTitle({ indexStatus: "U", worktreeStatus: "U" })).toBe("冲突：双方都修改");
    expect(mergeConflictTitle({ indexStatus: "A", worktreeStatus: "A" })).toBe("冲突：双方都添加");
    expect(mergeConflictTitle({ indexStatus: "A", worktreeStatus: "U" })).toBe("冲突：我方添加");
    expect(mergeConflictTitle({ indexStatus: "U", worktreeStatus: "A" })).toBe("冲突：对方添加");
    expect(mergeConflictTitle({ indexStatus: "D", worktreeStatus: "U" })).toBe("冲突：我方删除");
    expect(mergeConflictTitle({ indexStatus: "U", worktreeStatus: "D" })).toBe("冲突：对方删除");
    expect(mergeConflictTitle({ indexStatus: "D", worktreeStatus: "D" })).toBe("冲突：双方都删除");
    expect(mergeConflictStrike({ indexStatus: "U", worktreeStatus: "U" })).toBe(false);
    expect(mergeConflictStrike({ indexStatus: "D", worktreeStatus: "U" })).toBe(true);
    expect(mergeConflictStrike({ indexStatus: "U", worktreeStatus: "D" })).toBe(true);
    expect(mergeConflictStrike({ indexStatus: "D", worktreeStatus: "D" })).toBe(true);
  });
});

describe("folderGitStatus", () => {
  it("prefers conflict, then added, then renamed, and ignores deleted", () => {
    expect(folderGitStatus(["M", "U", "!"])).toBe("!");
    expect(folderGitStatus(["M", "U", "D"])).toBe("U");
    expect(folderGitStatus(["M", "A"])).toBe("U");
    expect(folderGitStatus(["A", "D"])).toBe("U");
    expect(folderGitStatus(["M", "D"])).toBe("M");
    expect(folderGitStatus(["D"])).toBe("");
    expect(folderGitStatus(["M", "R"])).toBe("R");
  });

  it("falls back to modified", () => {
    expect(folderGitStatus(["M"])).toBe("M");
  });

  it("is empty without child changes", () => {
    expect(folderGitStatus([])).toBe("");
  });
});
