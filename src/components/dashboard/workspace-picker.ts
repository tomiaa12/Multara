import type { Workspace, WorkspaceCandidate } from "../../domain/types";
import type { WorkspaceAddRequest } from "../../stores/app";
import {
  defaultNewBranchName,
  requirementBranchNames,
} from "../workbench/workspace-mode";

export type GitMode = "worktree-new" | "worktree-existing" | "current";

export type PickerItem = WorkspaceCandidate & {
  gitMode: GitMode;
  baseRef: string;
  checkoutName: string;
};

export type BoundWorkspace = {
  sourcePath: string;
  workPath: string;
  branch: string;
  git: boolean;
};

export function normalizeBindPath(path: string) {
  return path.replace(/^\\\\\?\\/i, "").replaceAll("\\", "/").replace(/\/+$/, "").toLowerCase();
}

export function boundWorkspacesOf(workspaces: Workspace[], projectId: string): BoundWorkspace[] {
  return workspaces
    .filter((workspace) => workspace.projectId === projectId)
    .map((workspace) => ({
      sourcePath: normalizeBindPath(workspace.sourcePath),
      workPath: normalizeBindPath(workspace.workPath),
      branch: workspace.branch?.trim() ?? "",
      git: workspace.kind === "git",
    }));
}

function sameRepo(path: string, bound: BoundWorkspace) {
  return normalizeBindPath(path) === bound.sourcePath;
}

/** 同一仓库里已经占着的检出分支。Git 不能把同一分支再迁进另一个 worktree。 */
export function takenCheckoutNames(sourcePath: string, bound: BoundWorkspace[]) {
  const names = new Set<string>();
  for (const item of bound) {
    if (!item.git || !item.branch || !sameRepo(sourcePath, item)) continue;
    names.add(item.branch);
  }
  return names;
}

function unusedBranchName(base: string, blocked: Set<string>) {
  if (!blocked.has(base)) return base;
  for (let index = 2; index < 100; index += 1) {
    const next = `${base}-${index}`;
    if (!blocked.has(next)) return next;
  }
  return `${base}-${blocked.size + 2}`;
}

export function knownBranchesOf(workspaces: Workspace[], projectId: string) {
  return requirementBranchNames(workspaces, projectId);
}

export function createPickerItem(
  candidate: WorkspaceCandidate,
  requirementName: string,
  knownBranches: string[],
  branchPrefix: string,
  bound: BoundWorkspace[] = [],
): PickerItem {
  const name = requirementName.trim() || candidate.name;
  const blocked = takenCheckoutNames(candidate.path, bound);
  for (const branch of candidate.branches) blocked.add(branch);
  return {
    ...candidate,
    gitMode: "worktree-new",
    baseRef: candidate.currentBranch ?? candidate.branches[0] ?? "HEAD",
    checkoutName:
      candidate.kind === "git"
        ? unusedBranchName(defaultNewBranchName(name, knownBranches, branchPrefix), blocked)
        : "",
  };
}

/** 迁出会失败的情况：新分支已存在，或该分支已经在这个仓库的 worktree 里。 */
export function checkoutBlocked(item: PickerItem, bound: BoundWorkspace[], siblings: PickerItem[] = []) {
  const name = item.checkoutName.trim();
  const path = normalizeBindPath(item.path);
  if (item.kind !== "git" || item.gitMode === "current") {
    if (bound.some((workspace) => workspace.workPath === path)) return true;
    return siblings.some(
      (other) =>
        other !== item &&
        (other.kind !== "git" || other.gitMode === "current") &&
        normalizeBindPath(other.path) === path,
    );
  }
  if (!name) return false;
  if (item.gitMode === "worktree-new" && item.branches.includes(name)) return true;
  if (takenCheckoutNames(item.path, bound).has(name)) return true;
  return siblings.some(
    (other) =>
      other !== item &&
      other.kind === "git" &&
      other.gitMode !== "current" &&
      normalizeBindPath(other.path) === path &&
      other.checkoutName.trim() === name,
  );
}

export function validatePicker(
  items: PickerItem[],
  bound: BoundWorkspace[],
): { code: "checkout" | "branch" | "empty"; name?: string } | null {
  const blocked = items.find((item) => checkoutBlocked(item, bound, items));
  if (blocked) return { code: "checkout", name: blocked.checkoutName.trim() || blocked.name };
  const missingName = items.find(
    (item) => item.kind === "git" && item.gitMode === "worktree-new" && !item.checkoutName.trim(),
  );
  if (missingName) return { code: "branch", name: missingName.name };
  if (!items.length) return { code: "empty" };
  return null;
}

export function buildWorkspaceRequests(items: PickerItem[]): WorkspaceAddRequest[] {
  return items.map((item) => ({
      name: item.name,
      path: item.path,
      mode:
        item.kind !== "git" || item.gitMode === "current"
          ? ("direct" as const)
          : ("isolated" as const),
      baseRef: item.gitMode === "worktree-new" ? item.baseRef : item.checkoutName,
      checkoutName: item.checkoutName.trim(),
      createBranch: item.gitMode === "worktree-new",
    }));
}
