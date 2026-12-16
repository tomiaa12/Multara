import { t } from "../../i18n";
import { mergeConflictKind } from "./tree-git-status";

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

/**
 * 暂存合并组。删除类冲突先逐个选择保留或删除；其余文件有冲突标记时再统一确认。
 * 中途取消则停，已经执行的删除保留（与 VS Code 相同）。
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
  },
): Promise<boolean> {
  const byPath = new Map(changes.map((file) => [file.path, file]));
  const keep = new Set<string>();
  const rest: string[] = [];
  for (const path of paths) {
    const file = byPath.get(path);
    const kind = file ? deletionConflictOf(file) : null;
    if (!kind) {
      if (file && mergeConflictKind(file)) rest.push(path);
      else keep.add(path);
      continue;
    }
    const choice = await io.chooseDeletion({ path, kind });
    if (choice === "cancel") return false;
    if (choice === "delete") await io.remove([path]);
    else keep.add(path);
  }
  const unresolved: string[] = [];
  for (const path of rest) {
    let content = "";
    try {
      content = await io.read(path);
    } catch {
      content = "<<<<<<<\n=======\n>>>>>>>\n";
    }
    if (fileHasConflictMarkers(content)) unresolved.push(path);
    else keep.add(path);
  }
  if (unresolved.length) {
    if (!(await io.confirmUnresolved(unresolved))) return false;
    for (const path of unresolved) keep.add(path);
  }
  const stage = paths.filter((path) => keep.has(path));
  if (stage.length) await io.stage(stage);
  return true;
}
