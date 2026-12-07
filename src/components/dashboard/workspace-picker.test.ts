// @vitest-environment node
import { describe, expect, test } from "vitest";
import type { WorkspaceCandidate } from "../../domain/types";
import {
  checkoutBlocked,
  createPickerItem,
  type BoundWorkspace,
  type PickerItem,
} from "./workspace-picker";

const repo: WorkspaceCandidate = {
  path: "/repo",
  name: "repo",
  kind: "git",
  branches: ["main", "feat/one"],
  currentBranch: "main",
};

const bound: BoundWorkspace[] = [
  { sourcePath: "/repo", workPath: "/work/a", branch: "feat/one", git: true },
];

function item(patch: Partial<PickerItem>): PickerItem {
  return {
    ...repo,
    gitMode: "worktree-new",
    baseRef: "main",
    checkoutName: "feat/two",
    ...patch,
  };
}

describe("checkoutBlocked", () => {
  test("allows the same repo on a new branch", () => {
    expect(checkoutBlocked(item({ checkoutName: "feat/two" }), bound)).toBe(false);
  });

  test("blocks a branch already checked out in a worktree", () => {
    expect(checkoutBlocked(item({ gitMode: "worktree-existing", checkoutName: "feat/one" }), bound)).toBe(true);
  });

  test("blocks creating a branch that already exists", () => {
    expect(checkoutBlocked(item({ checkoutName: "main" }), bound)).toBe(true);
  });

  test("blocks using the same directory twice", () => {
    expect(
      checkoutBlocked(item({ kind: "folder", gitMode: "current", checkoutName: "" }), [
        { sourcePath: "/repo", workPath: "/repo", branch: "", git: false },
      ]),
    ).toBe(true);
  });
});

describe("createPickerItem", () => {
  test("picks a branch name that is not already checked out", () => {
    expect(createPickerItem(repo, "登录", ["feat/one"], "feat", bound).checkoutName).toBe("feat/one-2");
  });
});
