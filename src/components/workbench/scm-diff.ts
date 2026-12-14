import { t } from "../../i18n";
import { languageFromFilePath } from "../../monaco-language";
import type { ScmGroupId, ScmOpenTarget } from "./scm-groups";
import { scmGroupLabel } from "./scm-groups";
import { gitStatusLetter } from "./tree-git-status";
import { fileNameOf } from "./workspace-mode";

export type ScmDiffPlan = {
  original: "empty" | "head" | "index" | { rev: string };
  modified: "empty" | "worktree" | "index" | { rev: string };
  label: string;
  short: string;
  /** 编辑器 tab 上的 Git 状态字母，对齐 VS Code 的文件装饰，不用「更改」这类词。 */
  badge: string;
  /** 有值时编辑器 tab 主文案用它 */
  tabName?: string;
};

export type ScmDiffContent = {
  original: string;
  modified: string;
  binary: boolean;
  language: string;
  label: string;
  short: string;
  badge: string;
  tabName?: string;
};

type RevisionText = { content: string; binary: boolean };

/** 工作区读文件：图片等媒体是 data URL，不能当文本 diff。 */
export type ScmWorktreeText = {
  content: string;
  language: string;
  binary?: boolean;
  media?: string;
};

const SHORT_HASH_LEN = 7;

export function isPreviewMedia(media: string | undefined): media is "image" | "audio" | "video" {
  return media === "image" || media === "audio" || media === "video";
}

/** 工作区侧是否应按二进制处理（含媒体预览 data URL）。 */
export function isBinaryWorktree(file: Pick<ScmWorktreeText, "content" | "binary" | "media">) {
  if (file.binary) return true;
  if (isPreviewMedia(file.media?.trim())) return true;
  if (/^data:(?:image|audio|video|application\/pdf)\b/i.test(file.content)) return true;
  if (file.content.includes("\0")) return true;
  return false;
}

/** 扩展名已能判断是媒体时，不必再 readWorkspaceFile（大图 data URL 会卡死）。 */
const MEDIA_PATH_RE =
  /\.(?:png|jpe?g|jpe|gif|webp|bmp|ico|avif|svg|mp3|wav|ogg|m4a|aac|flac|mp4|webm|mov|m4v|pdf)$/i;

export function isMediaPath(path: string) {
  return MEDIA_PATH_RE.test(path);
}

/** 工作区更改用状态字母（M/A/D/U/C），和 VS Code 标签上的 Git 装饰一致。 */
export function scmDiffBadge(group: ScmOpenTarget["group"], status?: string): string {
  if (group === "untracked") return "U";
  if (group === "merge") return "C";
  if (group === "commit" || group === "local") return "";
  const letter = status
    ? gitStatusLetter({
      indexStatus: group === "staged" ? status : " ",
      worktreeStatus: group === "staged" ? " " : status,
    })
    : "";
  return letter || "M";
}

function shortRev(rev: string) {
  return rev.slice(0, SHORT_HASH_LEN);
}

/** history diff 标题：name (parent) ↔ name (commit) */
export function scmCommitDiffTabName(input: {
  path: string;
  commit: string;
  parent: string | null | undefined;
  status?: string;
}) {
  const name = fileNameOf(input.path);
  const commitId = shortRev(input.commit);
  const parentId = input.parent ? shortRev(input.parent) : "";
  const added = input.status === "A" || input.status === "C" || !input.parent;
  const deleted = input.status === "D";
  if (added) return `${name} (${commitId})`;
  if (deleted) return `${name} (${parentId})`;
  return `${name} (${parentId}) \u2194 ${name} (${commitId})`;
}

/**
 * VS Code `resolveChangeCommand`：leftUri 为空时打开文件本身，有左侧才开 diff。
 * 未跟踪没有 HEAD/index。双方修改 / 双方添加打开带冲突标记的工作区文件。
 * 我方删除（DU）是基线 ↔ 传入，对方删除（UD）是基线 ↔ 当前。
 * 修改（changes）是 index ↔ 工作区，暂存（staged）是 HEAD ↔ index。
 */
export function scmOpensAsFile(group: ScmOpenTarget["group"], status?: string): boolean {
  if (group === "untracked") return true;
  if (group === "merge") return status !== "DU" && status !== "UD";
  // 暂存的新增文件在 HEAD 里没有旧内容。VS Code 的 leftUri 为空，直接打开文件本身。
  return group === "staged" && (status === "A" || status === "C");
}

export function scmDiffPlan(
  target: Pick<ScmOpenTarget, "group" | "commit" | "parent" | "status"> & { path?: string },
): ScmDiffPlan {
  if (target.group === "commit" && target.commit) {
    const added = target.status === "A" || target.status === "C";
    const deleted = target.status === "D";
    const tabName = scmCommitDiffTabName({
      path: target.path ?? "",
      commit: target.commit,
      parent: target.parent,
      status: target.status,
    });
    return {
      original: added || !target.parent ? "empty" : { rev: target.parent },
      modified: deleted ? "empty" : { rev: target.commit },
      label: tabName,
      short: "",
      badge: "",
      tabName,
    };
  }
  if (target.group === "staged") {
    return {
      original: "head",
      modified: "index",
      label: scmGroupLabel("staged"),
      short: t("scm.diff.short.staged"),
      badge: scmDiffBadge("staged", target.status),
    };
  }
  if (target.group === "untracked") {
    // 单击未跟踪项不会走到这里：VS Code 没有左侧版本，直接打开文件。保留计划给仍要做空 diff 的调用。
    return {
      original: "empty",
      modified: "worktree",
      label: t("scm.diff.untracked"),
      short: t("scm.diff.short.untracked"),
      badge: "U",
    };
  }
  if (target.group === "merge") {
    const name = fileNameOf(target.path ?? "");
    // DU：我们删了、对方改了 → 基线 (:1) ↔ 传入 (:3)，标题 (传入)。
    if (target.status === "DU") {
      const tabName = t("scm.diff.merge.theirs", { name });
      return {
        original: { rev: ":1" },
        modified: { rev: ":3" },
        label: tabName,
        short: t("scm.diff.short.merge"),
        badge: "C",
        tabName,
      };
    }
    // UD：对方删了、我们改了 → 基线 (:1) ↔ 当前 (:2)，标题 (当前)。
    if (target.status === "UD") {
      const tabName = t("scm.diff.merge.ours", { name });
      return {
        original: { rev: ":1" },
        modified: { rev: ":2" },
        label: tabName,
        short: t("scm.diff.short.merge"),
        badge: "C",
        tabName,
      };
    }
    return {
      original: "head",
      modified: "worktree",
      label: scmGroupLabel("merge"),
      short: t("scm.diff.short.merge"),
      badge: "C",
    };
  }
  return {
    original: "index",
    modified: "worktree",
    label: scmGroupLabel("changes"),
    short: t("scm.diff.short.changes"),
    badge: scmDiffBadge("changes", target.status),
  };
}

type ScmDiffSide = ScmDiffPlan["original"] | ScmDiffPlan["modified"];

type ScmDiffIo = {
  readWorktree: (path: string) => Promise<ScmWorktreeText | null>;
  readIndex: (path: string) => Promise<RevisionText>;
  readRevision: (revision: string, path: string) => Promise<RevisionText>;
};

async function readSide(
  side: ScmDiffSide,
  path: string,
  io: ScmDiffIo,
): Promise<{ content: string; binary: boolean; language?: string }> {
  if (side === "empty") return { content: "", binary: false };
  if (side === "worktree") {
    const file = await io.readWorktree(path);
    if (!file) return { content: "", binary: false };
    const binary = isBinaryWorktree(file);
    return {
      content: binary ? "" : file.content,
      binary,
      language: file.language,
    };
  }
  if (side === "index") return io.readIndex(path);
  if (side === "head") return io.readRevision("HEAD", path);
  return io.readRevision(side.rev, path);
}

export async function loadScmDiff(
  target: ScmOpenTarget,
  io: ScmDiffIo,
): Promise<ScmDiffContent> {
  const plan = scmDiffPlan(target);
  const [original, modified] = await Promise.all([
    readSide(plan.original, target.path, io),
    readSide(plan.modified, target.path, io),
  ]);
  const binary = original.binary || modified.binary;
  return {
    // 任一侧是二进制/媒体时两侧都清空，避免 data URL 进 Monaco。
    original: binary ? "" : original.content,
    modified: binary ? "" : modified.content,
    binary,
    language: modified.language || original.language || languageFromFilePath(target.path),
    label: plan.label,
    short: plan.short,
    badge: plan.badge,
    tabName: plan.tabName,
  };
}

export function scmDiffId(target: ScmOpenTarget) {
  if (target.group === "local" && target.localId) {
    return `${target.workspaceId}:local:${target.localId}:${target.path}`;
  }
  if (target.group === "commit" && target.commit) {
    return `${target.workspaceId}:commit:${target.commit}:${target.path}`;
  }
  return `${target.workspaceId}:${target.group satisfies ScmGroupId | "commit" | "local"}:${target.path}`;
}
