import { t } from "../../i18n";

export type GitStatusLetter = "M" | "U" | "A" | "D" | "R" | "C" | "!" | "";

function isConflict(indexStatus: string, worktreeStatus: string) {
  return mergeConflictKind({ indexStatus, worktreeStatus }) !== null;
}

/** `git status --porcelain` 的 XY。和 VS Code `Status` 的合并项一一对应。 */
export type MergeConflictKind =
  | "both-modified"
  | "both-added"
  | "both-deleted"
  | "added-by-us"
  | "added-by-them"
  | "deleted-by-us"
  | "deleted-by-them";

export function mergeConflictKind(status: {
  indexStatus: string;
  worktreeStatus: string;
}): MergeConflictKind | null {
  switch (status.indexStatus + status.worktreeStatus) {
    case "UU": return "both-modified";
    case "AA": return "both-added";
    case "DD": return "both-deleted";
    case "AU": return "added-by-us";
    case "UA": return "added-by-them";
    case "DU": return "deleted-by-us";
    case "UD": return "deleted-by-them";
    default: return null;
  }
}

/** 删除类冲突在列表里加删除线。角标字母与 VS Code 一样是 !。 */
export function mergeConflictStrike(status: {
  indexStatus: string;
  worktreeStatus: string;
}) {
  const kind = mergeConflictKind(status);
  return kind === "both-deleted" || kind === "deleted-by-us" || kind === "deleted-by-them";
}

export function mergeConflictTitle(status: {
  indexStatus: string;
  worktreeStatus: string;
}) {
  const kind = mergeConflictKind(status);
  if (kind === "both-modified") return t("git.conflict.bothModified");
  if (kind === "both-added") return t("git.conflict.bothAdded");
  if (kind === "both-deleted") return t("git.conflict.bothDeleted");
  if (kind === "added-by-us") return t("git.conflict.addedByUs");
  if (kind === "added-by-them") return t("git.conflict.addedByThem");
  if (kind === "deleted-by-us") return t("git.conflict.deletedByUs");
  if (kind === "deleted-by-them") return t("git.conflict.deletedByThem");
  return t("git.status.C");
}

export function gitStatusLetter(status: {
  worktreeStatus: string;
  indexStatus: string;
}): GitStatusLetter {
  if (isConflict(status.indexStatus, status.worktreeStatus)) return "!";
  const value =
    status.worktreeStatus !== " " ? status.worktreeStatus : status.indexStatus;
  if (value === "?") return "U";
  if (value === "C") return "A";
  if (value === "M" || value === "A" || value === "D" || value === "R") return value;
  return value.trim() ? "M" : "";
}

export function gitStatusLetterFor(
  status: { worktreeStatus: string; indexStatus: string },
  side: "index" | "worktree",
): GitStatusLetter {
  if (isConflict(status.indexStatus, status.worktreeStatus)) return "!";
  if (side === "index") {
    return gitStatusLetter({ indexStatus: status.indexStatus, worktreeStatus: " " });
  }
  return gitStatusLetter({ indexStatus: " ", worktreeStatus: status.worktreeStatus });
}

export function gitStatusClass(letter: string) {
  if (letter === "U") return "git-untracked";
  if (letter === "A") return "git-added";
  if (letter === "D") return "git-deleted";
  if (letter === "R") return "git-renamed";
  if (letter === "!" || letter === "C") return "git-conflict";
  return letter ? "git-modified" : "";
}

export function gitStatusTitle(letter: string) {
  if (!letter || letter === "") return "";
  if (letter === "!" || letter === "C") return t("git.status.C");
  return t(`git.status.${letter}`);
}

/** 文件夹只汇总会冒泡的状态。删除不向父目录冒泡，删除线只留在文件自己身上。 */
export function folderGitStatus(letters: string[]): GitStatusLetter {
  const present = letters.filter((letter) => letter && letter !== "D");
  if (present.some((letter) => letter === "!" || letter === "C")) return "!";
  if (present.some((letter) => letter === "A" || letter === "U")) return "U";
  if (present.some((letter) => letter === "R")) return "R";
  return present.length ? "M" : "";
}
