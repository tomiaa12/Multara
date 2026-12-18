import { beforeEach, describe, expect, test } from "vitest";
import { applyLanguageSetting } from "../../i18n";
import {
  deletionConflictMessage,
  deletionConflictOf,
  fileHasConflictMarkers,
  resolveMergeStage,
  unresolvedStageMessage,
} from "./scm-stage-conflict";

beforeEach(() => applyLanguageSetting("zh-CN"));

const conflict = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\n";

describe("fileHasConflictMarkers", () => {
  test("matches a real conflict and ignores the word inside a sentence", () => {
    expect(fileHasConflictMarkers(conflict)).toBe(true);
    expect(fileHasConflictMarkers("keep <<<<<<< inside a line\n")).toBe(false);
    expect(fileHasConflictMarkers("ours\n")).toBe(false);
  });
});

describe("resolveMergeStage", () => {
  test("asks before staging a file that still has markers", async () => {
    const staged: string[][] = [];
    const ok = await resolveMergeStage(
      [{ path: "a.ts", indexStatus: "U", worktreeStatus: "U" }],
      ["a.ts"],
      {
        read: async () => conflict,
        confirmUnresolved: async (paths) => {
          expect(paths).toEqual(["a.ts"]);
          return true;
        },
        chooseDeletion: async () => "cancel",
        remove: async () => undefined,
        stage: async (paths) => {
          staged.push(paths);
        },
      },
    );
    expect(ok).toBe(true);
    expect(staged).toEqual([["a.ts"]]);
    expect(unresolvedStageMessage(["src/a.ts"])).toBe("确定要暂存仍含合并冲突的 a.ts 吗？");
  });

  test("does not stage when the unresolved prompt is declined", async () => {
    let staged = false;
    const ok = await resolveMergeStage(
      [{ path: "a.ts", indexStatus: "U", worktreeStatus: "U" }],
      ["a.ts"],
      {
        read: async () => conflict,
        confirmUnresolved: async () => false,
        chooseDeletion: async () => "cancel",
        remove: async () => undefined,
        stage: async () => {
          staged = true;
        },
      },
    );
    expect(ok).toBe(false);
    expect(staged).toBe(false);
  });

  test("stages a resolved conflict without asking", async () => {
    const staged: string[][] = [];
    await resolveMergeStage(
      [{ path: "a.ts", indexStatus: "U", worktreeStatus: "U" }],
      ["a.ts", "b.ts"],
      {
        read: async () => "resolved\n",
        confirmUnresolved: async () => {
          throw new Error("should not ask");
        },
        chooseDeletion: async () => "cancel",
        remove: async () => undefined,
        stage: async (paths) => {
          staged.push(paths);
        },
      },
    );
    expect(staged).toEqual([["a.ts", "b.ts"]]);
  });

  test("deletion conflicts choose keep or delete before any other staging", async () => {
    const removed: string[] = [];
    const staged: string[][] = [];
    const ok = await resolveMergeStage(
      [
        { path: "ours.ts", indexStatus: "U", worktreeStatus: "D" },
        { path: "theirs.ts", indexStatus: "D", worktreeStatus: "U" },
      ],
      ["ours.ts", "theirs.ts"],
      {
        read: async () => "",
        confirmUnresolved: async () => true,
        chooseDeletion: async (file) => (file.kind === "deleted-by-them" ? "keep" : "delete"),
        remove: async (paths) => {
          removed.push(...paths);
        },
        stage: async (paths) => {
          staged.push(paths);
        },
      },
    );
    expect(ok).toBe(true);
    expect(removed).toEqual(["theirs.ts"]);
    expect(staged).toEqual([["ours.ts"]]);
    expect(deletionConflictOf({ indexStatus: "U", worktreeStatus: "D" })).toBe("deleted-by-them");
    expect(deletionConflictOf({ indexStatus: "D", worktreeStatus: "U" })).toBe("deleted-by-us");
    expect(deletionConflictMessage("ours.ts", "deleted-by-them")).toContain("ours.ts");
  });

  test("asks about conflict markers before a deletion prompt", async () => {
    const order: string[] = [];
    const ok = await resolveMergeStage(
      [
        { path: "gone.ts", indexStatus: "D", worktreeStatus: "U" },
        { path: "a.ts", indexStatus: "U", worktreeStatus: "U" },
      ],
      ["gone.ts", "a.ts"],
      {
        read: async () => conflict,
        confirmUnresolved: async () => {
          order.push("unresolved");
          return false;
        },
        chooseDeletion: async () => {
          order.push("deletion");
          return "keep";
        },
        remove: async () => undefined,
        stage: async () => {
          throw new Error("should not stage");
        },
      },
    );
    expect(order).toEqual(["unresolved"]);
    expect(ok).toBe(false);
  });

  test("added-by-us still asks even without conflict markers", async () => {
    let asked = false;
    const staged: string[][] = [];
    await resolveMergeStage(
      [{ path: "a.ts", indexStatus: "A", worktreeStatus: "U" }],
      ["a.ts"],
      {
        read: async () => "clean\n",
        confirmUnresolved: async () => {
          asked = true;
          return true;
        },
        chooseDeletion: async () => "cancel",
        remove: async () => undefined,
        stage: async (paths) => {
          staged.push(paths);
        },
      },
    );
    expect(asked).toBe(true);
    expect(staged).toEqual([["a.ts"]]);
  });

  test("stage all merge asks deletions first and keeps that choice if the conflict prompt is declined", async () => {
    const staged: string[][] = [];
    const order: string[] = [];
    const ok = await resolveMergeStage(
      [
        { path: "gone.ts", indexStatus: "D", worktreeStatus: "U" },
        { path: "a.ts", indexStatus: "U", worktreeStatus: "U" },
      ],
      ["gone.ts", "a.ts"],
      {
        deletionsFirst: true,
        read: async () => conflict,
        confirmUnresolved: async () => {
          order.push("unresolved");
          return false;
        },
        chooseDeletion: async () => {
          order.push("deletion");
          return "keep";
        },
        remove: async () => undefined,
        stage: async (paths) => {
          staged.push(paths);
        },
      },
    );
    expect(order).toEqual(["deletion", "unresolved"]);
    expect(ok).toBe(false);
    expect(staged).toEqual([["gone.ts"]]);
  });

  test("stops the rest of the stage when a deletion prompt is cancelled", async () => {
    let staged = false;
    const ok = await resolveMergeStage(
      [
        { path: "gone.ts", indexStatus: "U", worktreeStatus: "D" },
        { path: "a.ts", indexStatus: "U", worktreeStatus: "U" },
      ],
      ["gone.ts", "a.ts"],
      {
        read: async () => conflict,
        confirmUnresolved: async () => true,
        chooseDeletion: async () => "cancel",
        remove: async () => undefined,
        stage: async () => {
          staged = true;
        },
      },
    );
    expect(ok).toBe(false);
    expect(staged).toBe(false);
  });
});
