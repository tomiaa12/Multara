import { t } from "../../i18n";

export type ScmPrimaryAction = "commit" | "publish" | "sync";

/** 合并进行中：冲突组清空且说明非空才能继续。平时仍要有已暂存的改动。 */
export function canCommitChanges(input: {
  merging: boolean;
  unresolved: number;
  message: string;
  staged: boolean;
}): boolean {
  if (!input.message.trim()) return false;
  if (input.merging) return input.unresolved === 0;
  return input.staged;
}

export function canPublishBranch(repository: {
  hasRemote: boolean;
  upstream: string | null;
  merging: boolean;
}): boolean {
  return Boolean(repository.hasRemote && !repository.upstream && !repository.merging);
}

export function scmPrimaryAction(
  repository: {
    hasRemote: boolean;
    upstream: string | null;
    merging: boolean;
    ahead?: number;
    behind?: number;
  },
  canCommitNow = false,
): ScmPrimaryAction {
  if (canCommitNow) return "commit";
  if (canPublishBranch(repository)) return "publish";
  if (
    canSyncChanges({
      hasRemote: repository.hasRemote,
      upstream: repository.upstream,
      merging: repository.merging,
      ahead: repository.ahead ?? 0,
      behind: repository.behind ?? 0,
    })
  ) {
    return "sync";
  }
  return "commit";
}

export function scmBusyTitle(busy: string, own: string | string[], title: string) {
  const keys = Array.isArray(own) ? own : [own];
  if (busy && !keys.includes(busy)) return t("scm.busyOtherWorkspace");
  return title;
}

/** 每个工作区只看自己的进行中操作，别的仓库正在发布不会把这一条清掉。 */
export function workspaceBusyKey(keys: readonly string[], workspaceId: string): string {
  return keys.find((key) => key.endsWith(`:${workspaceId}`)) ?? "";
}

export function retainBusyKey(keys: readonly string[], key: string): string[] {
  return keys.includes(key) ? [...keys] : [...keys, key];
}

export function releaseBusyKey(keys: readonly string[], key: string): string[] {
  return keys.filter((item) => item !== key);
}

const commitMessageHistory = new Map<string, string[]>();
const commitMessageCursor = new Map<string, number>();

export function rememberCommitMessage(workspaceId: string, message: string) {
  const text = message.trim();
  if (!text) return;
  const previous = commitMessageHistory.get(workspaceId) ?? [];
  commitMessageHistory.set(
    workspaceId,
    [text, ...previous.filter((item) => item !== text)].slice(0, 50),
  );
  commitMessageCursor.set(workspaceId, -1);
}

export function stepCommitMessage(workspaceId: string, direction: "older" | "newer"): string | null {
  const list = commitMessageHistory.get(workspaceId) ?? [];
  if (!list.length) return null;
  let cursor = commitMessageCursor.get(workspaceId) ?? -1;
  if (direction === "older") {
    if (cursor + 1 >= list.length) return list[list.length - 1] ?? null;
    cursor += 1;
  } else if (cursor <= 0) {
    commitMessageCursor.set(workspaceId, -1);
    return "";
  } else {
    cursor -= 1;
  }
  commitMessageCursor.set(workspaceId, cursor);
  return list[cursor] ?? null;
}

export function resetCommitMessageCursor(workspaceId: string) {
  commitMessageCursor.set(workspaceId, -1);
}

/** 对齐 VS Code：输入为空，或仍是上一次 git 准备的说明时，才换成新的 MERGE_MSG / SQUASH_MSG。 */
export function applyPreparedCommitMessage(current: string, previous: string, next: string) {
  if (current && current !== previous) return current;
  return next;
}

export function canSyncChanges(repository: {
  hasRemote: boolean;
  upstream: string | null;
  merging: boolean;
  ahead: number;
  behind: number;
}): boolean {
  return Boolean(
    repository.hasRemote &&
      repository.upstream &&
      !repository.merging &&
      (repository.ahead > 0 || repository.behind > 0),
  );
}

export function publishStagedLeftNotice() {
  return t("scm.publish.stagedLeftNotice");
}

export function publishSkipsStagedChanges(message: string, stagedCount: number) {
  return stagedCount > 0 && !message.trim();
}

export function publishWithoutCommitConfirm(stagedCount: number) {
  return t("scm.publish.skipStagedConfirm", { count: stagedCount });
}

function discardName(path: string) {
  const trimmed = path.replace(/\/+$/, "");
  return trimmed.split(/[\\/]/).pop() || trimmed || path;
}

export function discardConfirmMessage(
  files: Array<{ path: string; worktreeStatus: string }>,
): string | null {
  if (!files.length) return null;
  const untrackedDirs = files.filter(
    (file) => file.worktreeStatus === "?" && file.path.endsWith("/"),
  );
  const untrackedFiles = files.filter(
    (file) => file.worktreeStatus === "?" && !file.path.endsWith("/"),
  );
  const tracked = files.length - untrackedDirs.length - untrackedFiles.length;
  if (files.length === 1 && untrackedFiles.length === 1) {
    return t("scm.discard.confirmDeleteUntrackedFile", { name: discardName(untrackedFiles[0].path) });
  }
  if (files.length === 1 && untrackedDirs.length === 1) {
    return t("scm.discard.confirmDeleteUntrackedDir", { name: discardName(untrackedDirs[0].path) });
  }
  if (files.length === 1 && tracked === 1) {
    return t("scm.discard.confirmRevertFile", { name: discardName(files[0].path) });
  }
  const parts: string[] = [];
  if (tracked) parts.push(t("scm.discard.partRevertTracked", { count: tracked }));
  if (untrackedFiles.length) parts.push(t("scm.discard.partDeleteUntrackedFiles", { count: untrackedFiles.length }));
  if (untrackedDirs.length) {
    parts.push(t("scm.discard.partDeleteUntrackedDirs", { count: untrackedDirs.length }));
  }
  if (!parts.length) return null;
  return t("scm.discard.confirmIrreversible", { detail: parts.join(t("common.joinAnd")) });
}
