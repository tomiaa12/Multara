import { beforeEach, describe, expect, test } from "vitest";
import { applyLanguageSetting } from "../../i18n";
import {
  MERGE_FILTER_ALL,
  MERGE_FILTER_RECENT,
  MERGE_FILTER_SELECTED,
  MERGE_PLAN_CONFLICT,
  MERGE_PLAN_FAST_FORWARD,
  MERGE_PLAN_MERGE,
  activeMergeForProject,
  gitWorkspacesForProject,
  railGitWorkspaces,
  canMergePlan,
  mergeBranchGroups,
  mergePlanBadge,
  mergeQueueSummary,
  mergeResultLines,
  mergeRunBadge,
  mergeRunOrder,
  rememberMergeTargets,
  sourceHasActiveMerge,
} from "./merge-targets";

beforeEach(() => {
  applyLanguageSetting("zh-CN");
});

describe("merge targets", () => {
  test("groups recent branches once and keeps the rest under local or remote", () => {
    const groups = mergeBranchGroups({
      locals: ["main", "develop", "hotfix/pay"],
      remotes: ["origin/staging"],
      recent: ["main", "develop"],
      filter: MERGE_FILTER_ALL,
      query: "",
      selected: ["main"],
    });
    expect(groups.map((group) => group.label)).toEqual(["常用 · 上次选过", "本地分支", "远程分支"]);
    expect(groups[0]?.rows.map((row) => row.name)).toEqual(["main", "develop"]);
    expect(groups[0]?.rows.every((row) => !row.localCopy)).toBe(true);
    expect(groups[1]?.rows.map((row) => row.name)).toEqual(["hotfix/pay"]);
  });

  test("searching ranks exact and prefix matches first, local and remote mixed", () => {
    const groups = mergeBranchGroups({
      locals: ["feature/uat-fix", "uat2", "main"],
      remotes: ["origin/uat", "origin2/uat", "origin/release-uat"],
      recent: [],
      filter: MERGE_FILTER_ALL,
      query: "uat",
      selected: [],
    });
    expect(groups).toHaveLength(1);
    expect(groups[0]?.rows.map((row) => row.name)).toEqual([
      "origin/uat", "origin2/uat", "uat2", "feature/uat-fix", "origin/release-uat",
    ]);
  });

  test("each remote gets its own group when there are several", () => {
    const groups = mergeBranchGroups({
      locals: ["main"],
      remotes: ["origin/main", "origin2/main", "origin2/uat"],
      recent: [],
      filter: MERGE_FILTER_ALL,
      query: "",
      selected: [],
    });
    expect(groups.map((group) => group.label)).toEqual(["本地分支", "远程分支 · origin", "远程分支 · origin2"]);
  });

  test("recent picks from other projects are skipped only when missing here", () => {
    const groups = mergeBranchGroups({
      locals: ["main", "uat"],
      remotes: [],
      recent: ["gone", "uat", "elsewhere", "main"],
      filter: MERGE_FILTER_ALL,
      query: "",
      selected: [],
    });
    expect(groups[0]?.rows.map((row) => row.name)).toEqual(["uat", "main"]);
  });

  test("selected and recent filters only show that set", () => {
    const selected = mergeBranchGroups({
      locals: ["main", "develop"],
      remotes: [],
      recent: ["main"],
      filter: MERGE_FILTER_SELECTED,
      query: "dev",
      selected: ["main", "develop"],
    });
    expect(selected[0]?.rows.map((row) => row.name)).toEqual(["develop"]);
    const recent = mergeBranchGroups({
      locals: ["main"],
      remotes: ["origin/main"],
      recent: ["origin/main"],
      filter: MERGE_FILTER_RECENT,
      query: "",
      selected: [],
    });
    expect(recent[0]?.rows.map((row) => row.name)).toEqual(["origin/main"]);
    expect(recent[0]?.rows[0]?.localCopy).toBe(true);
  });

  test("opening a project prefers its newest in-progress merge", () => {
    const older = { projectId: "req", createdAt: "2026-11-25T09:14:00.000Z" };
    const newer = { projectId: "req", createdAt: "2026-11-25T09:14:15.000Z" };
    const other = { projectId: "other", createdAt: "2026-11-25T10:00:00.000Z" };
    expect(activeMergeForProject([older, other, newer], "req")).toBe(newer);
    expect(activeMergeForProject([other], "req")).toBeNull();
    expect(activeMergeForProject(undefined, "req")).toBeNull();
  });

  test("git list follows the requirement's conflict merges, not the chat tab", () => {
    const workspaces = [
      { id: "client", projectId: "req", sessionId: "" },
      { id: "web", projectId: "req", sessionId: "" },
      { id: "merge-client", projectId: "req", sessionId: "merge-session" },
      { id: "other", projectId: "other", sessionId: "" },
    ];
    expect(gitWorkspacesForProject(workspaces, [], "req").map((item) => item.id)).toEqual(["client", "web"]);
    expect(gitWorkspacesForProject(workspaces, [{
      projectId: "req",
      workspaceId: "merge-client",
      sourceWorkspaceId: "client",
    }], "req").map((item) => item.id)).toEqual(["merge-client", "web"]);
    const both = gitWorkspacesForProject([
      ...workspaces,
      { id: "merge-release", projectId: "req", sessionId: "merge-release-session" },
    ], [
      { projectId: "req", workspaceId: "merge-client", sourceWorkspaceId: "client" },
      { projectId: "req", workspaceId: "merge-release", sourceWorkspaceId: "client" },
    ], "req").map((item) => item.id);
    expect(both).toHaveLength(3);
    expect(both).toEqual(expect.arrayContaining(["merge-client", "merge-release", "web"]));
    expect(both).not.toContain("client");
  });

  test("the side rail git list matches the workbench once a conflict merge exists", () => {
    const all = [
      { id: "client", projectId: "req", sessionId: "" },
      { id: "web", projectId: "req", sessionId: "" },
      { id: "merge-client", projectId: "req", sessionId: "merge-session" },
    ];
    const shown = [all[0]!, all[1]!];
    expect(railGitWorkspaces(shown, all, []).map((item) => item.id)).toEqual(["client", "web"]);
    expect(railGitWorkspaces(shown, all, [{
      projectId: "req",
      workspaceId: "merge-client",
      sourceWorkspaceId: "client",
    }]).map((item) => item.id)).toEqual(["merge-client", "web"]);
  });

  test("an open conflict merge blocks another merge from the same workspace", () => {
    const sessions = [{ sourceWorkspaceId: "client" }];
    expect(sourceHasActiveMerge(sessions, "client")).toBe(true);
    expect(sourceHasActiveMerge(sessions, "web")).toBe(false);
    expect(sourceHasActiveMerge(undefined, "client")).toBe(false);
  });

  test("conflicts run after clean targets, and recent picks stay in front", () => {
    expect(mergeRunOrder([
      { plan: MERGE_PLAN_CONFLICT },
      { plan: MERGE_PLAN_FAST_FORWARD },
      { plan: MERGE_PLAN_MERGE },
    ]).map((item) => item.plan)).toEqual([MERGE_PLAN_FAST_FORWARD, MERGE_PLAN_MERGE, MERGE_PLAN_CONFLICT]);
    expect(rememberMergeTargets(["main", "old"], ["develop", "main"])).toEqual(["develop", "main", "old"]);
    expect(canMergePlan(MERGE_PLAN_MERGE)).toBe(true);
    expect(mergePlanBadge(MERGE_PLAN_CONFLICT)).toBe("预计冲突");
    expect(mergeRunBadge("running")).toBe("合并中");
    expect(mergeRunBadge("stopped")).toBe("未继续");
  });

  test("queue and result copy follows the plan", () => {
    expect(mergeQueueSummary({
      branch: "release/2.4",
      display: "release/2.4",
      exists: true,
      hasRemoteBranch: true,
      commits: 2,
      files: 2,
      plan: MERGE_PLAN_CONFLICT,
      targetAhead: 1,
      conflictFiles: ["src/auth.ts", "src/login.vue"],
    }, false, "")).toBe("预计 2 个文件冲突：src/auth.ts、src/login.vue");
    expect(mergeResultLines({
      status: "merged",
      pushRequested: true,
      result: {
        status: "merged",
        sourceLabel: "feature/login",
        targetDisplay: "origin/main",
        commit: "a3f9c21",
        fastForward: true,
        pushed: true,
        localUpdated: true,
        notes: [],
        conflicts: [],
      },
    })[0]?.text).toBe("已快进到 a3f9c21 · 已更新本地分支 · 已推送到 origin/main");
    expect(mergeResultLines({ status: "queued", pushRequested: false })[0]?.text).toBe("等待合并");
    expect(mergeResultLines({ status: "running", pushRequested: false })[0]?.text).toBe("正在合并…");
    expect(mergeResultLines({ status: "stopped", pushRequested: false })[0]?.text).toBe("未继续，前面的分支没有合并成功");
    expect(mergeResultLines({
      status: "error",
      pushRequested: true,
      error: '@@multara-hook@@{"kind":"local_hook","repairable":true,"skippable":true,"operation":"push"}\n推送被本地 pre-push 拦住\n缺少 node_modules',
    })).toEqual([]);
    expect(mergeResultLines({ status: "error", pushRequested: true, error: "推送到 origin/uat 失败：rejected" })[0]?.text).toBe("推送到 origin/uat 失败：rejected");
    expect(mergeResultLines({
      status: "conflict",
      pushRequested: false,
      result: {
        status: "conflict",
        sourceLabel: "feature/login",
        targetDisplay: "main",
        fastForward: false,
        pushed: false,
        localUpdated: false,
        notes: [],
        conflicts: ["src/auth.ts"],
      },
    })[0]?.text).toBe("已在临时工作区开始合并，当前工作区没有变化");
  });
});
