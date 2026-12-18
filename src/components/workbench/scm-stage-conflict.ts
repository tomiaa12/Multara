import { t } from "../../i18n";
import { chooseDialog, confirmDialog } from "../ui/confirm-dialog";
import { mergeConflictKind, type MergeConflictKind } from "./tree-git-status";

export type DeletionConflict = "deleted-by-them" | "deleted-by-us";

type StatusFile = { path: string; indexStatus: string; worktreeStatus: string };

/** 与 VS Code `grep` 冲突标记同一条：行首 <<<<<<< / ======= / >>>>>>>。 */
export function fileHasConflictMarkers(content: string): boolean {
  return /^(?:<{7}\s|={7}$|>{7}\s)/m.test(content);
}

export function deletionConflictOf(file: {
  indexStatus: string;
  worktreeStatus: string;
}): DeletionConflict | null {
  const kind = mergeConflictKind(file);
  if (kind === "deleted-by-them" || kind === "deleted-by-us") return kind;
  return null;
}

function baseName(path: string) {
  const trimmed = path.replace(/[/\\]+$/, "");
  return trimmed.split(/[/\\]/).pop() || trimmed;
}

export function unresolvedStageMessage(paths: string[]): string {
  if (paths.length === 1) return t("scm.stageConflict.one", { name: baseName(paths[0]) });
  return t("scm.stageConflict.many", { count: paths.length });
}

export function deletionConflictMessage(path: string, kind: DeletionConflict): string {
  const name = baseName(path);
  return kind === "deleted-by-them"
    ? t("scm.deletionConflict.byThem", { name })
    : t("scm.deletionConflict.byUs", { name });
}

/** 列表「+」、分组「全部暂存」、diff 槽和文件树暂存共用这一套弹窗。 */
export function mergeStageDialogs(): {
  confirmUnresolved: (paths: string[]) => Promise<boolean>;
  chooseDeletion: (file: { path: string; kind: DeletionConflict }) => Promise<"keep" | "delete" | "cancel">;
} {
  return {
    confirmUnresolved: (pending) => confirmDialog(unresolvedStageMessage(pending), {
      type: "warning",
      primary: t("scm.stageConflict.yes"),
    }),
    chooseDeletion: async (file) => {
      const keep = file.kind === "deleted-by-them"
        ? t("scm.deletionConflict.keepOurs")
        : t("scm.deletionConflict.keepTheirs");
      const choice = await chooseDialog(deletionConflictMessage(file.path, file.kind), {
        type: "info",
        primary: keep,
        secondary: t("scm.deletionConflict.deleteFile"),
      });
      if (choice === "primary") return "keep";
      if (choice === "secondary") return "delete";
      return "cancel";
    },
  };
}

function checksConflictMarkers(kind: MergeConflictKind) {
  return kind === "both-modified" || kind === "both-added";
}

/**
 * 暂存合并项，对齐 VS Code。
 * 选中文件（git.stage）：先确认仍含冲突的文件，再逐个处理删除冲突。
 * 合并组的全部暂存（git.stageAllMerge）：先处理删除冲突，再确认其余冲突。
 * 保留会立刻暂存，删除会立刻 git rm；取消则停，已经做完的保留。
 */
export async function resolveMergeStage(
  changes: StatusFile[],
  paths: string[],
  io: {
    read: (path: string) => Promise<string>;
    confirmUnresolved: (paths: string[]) => Promise<boolean>;
    chooseDeletion: (file: { path: string; kind: DeletionConflict }) => Promise<"keep" | "delete" | "cancel">;
    remove: (paths: string[]) => Promise<void>;
    stage: (paths: string[]) => Promise<void>;
    /** 合并组标题上的「+」。单个文件和多选走 git.stage，先问冲突标记。 */
    deletionsFirst?: boolean;
  },
): Promise<boolean> {
  const byPath = new Map(changes.map((file) => [file.path, file]));
  const keep = new Set<string>();
  const marked: string[] = [];
  const forced: string[] = [];
  const deletions: Array<{ path: string; kind: DeletionConflict }> = [];
  for (const path of paths) {
    const file = byPath.get(path);
    const kind = file ? mergeConflictKind(file) : null;
    if (!kind) {
      keep.add(path);
      continue;
    }
    if (kind === "deleted-by-us" || kind === "deleted-by-them") {
      deletions.push({ path, kind });
      continue;
    }
    if (checksConflictMarkers(kind)) marked.push(path);
    else forced.push(path);
  }

  const askDeletions = async () => {
    for (const file of deletions) {
      const choice = await io.chooseDeletion(file);
      if (choice === "cancel") return false;
      if (choice === "delete") await io.remove([file.path]);
      else await io.stage([file.path]);
    }
    return true;
  };

  const askUnresolved = async () => {
    const unresolved = [...forced];
    for (const path of marked) {
      let content = "";
      try {
        content = await io.read(path);
      } catch {
        content = "<<<<<<<\n=======\n>>>>>>>\n";
      }
      if (fileHasConflictMarkers(content)) unresolved.push(path);
      else keep.add(path);
    }
    if (!unresolved.length) return true;
    if (!(await io.confirmUnresolved(unresolved))) return false;
    for (const path of unresolved) keep.add(path);
    return true;
  };

  if (io.deletionsFirst) {
    if (!(await askDeletions())) return false;
    if (!(await askUnresolved())) return false;
  } else if (!(await askUnresolved()) || !(await askDeletions())) {
    return false;
  }
  const stage = paths.filter((path) => keep.has(path));
  if (stage.length) await io.stage(stage);
  return true;
}
