import { languageFromFilePath } from "../../monaco-language";
import { isMediaPath } from "../workbench/scm-diff";
import type { ScmOpenTarget } from "../workbench/scm-groups";

export type CommitDiffFile = {
  path: string;
  status: string;
  original: string;
  modified: string;
  language: string;
  binary: boolean;
  /** false：只占位，正文还没读。缺省视为已经带上正文。 */
  loaded?: boolean;
  tooLarge?: boolean;
  loadError?: string;
};

/** 同时最多读几个文件的对照正文。 */
export const MULTI_DIFF_LOAD_CONCURRENCY = 2;
/** 内存里最多留这么多份已读正文；滚出视口的先丢掉。 */
export const MULTI_DIFF_RETAIN = 16;
export const MULTI_DIFF_MAX_CHARS = 256 * 1024;
export const MULTI_DIFF_MAX_LINES = 4000;

export function stubCommitDiffFile(target: Pick<ScmOpenTarget, "path" | "status">): CommitDiffFile {
  const media = isMediaPath(target.path);
  return {
    path: target.path,
    status: target.status || "M",
    original: "",
    modified: "",
    language: languageFromFilePath(target.path),
    binary: media,
    loaded: media,
  };
}

export function isCommitDiffTooLarge(original: string, modified: string) {
  if (original.length > MULTI_DIFF_MAX_CHARS || modified.length > MULTI_DIFF_MAX_CHARS) return true;
  return lineCount(original) > MULTI_DIFF_MAX_LINES || lineCount(modified) > MULTI_DIFF_MAX_LINES;
}

export function finalizeCommitDiffFile(
  stub: CommitDiffFile,
  loaded: Pick<CommitDiffFile, "original" | "modified" | "language" | "binary">,
): CommitDiffFile {
  if (loaded.binary) {
    return {
      ...stub,
      original: "",
      modified: "",
      language: loaded.language || stub.language,
      binary: true,
      loaded: true,
      tooLarge: false,
      loadError: undefined,
    };
  }
  if (isCommitDiffTooLarge(loaded.original, loaded.modified)) {
    return {
      ...stub,
      original: "",
      modified: "",
      language: loaded.language || stub.language,
      binary: false,
      loaded: true,
      tooLarge: true,
      loadError: undefined,
    };
  }
  return {
    ...stub,
    original: loaded.original,
    modified: loaded.modified,
    language: loaded.language || stub.language,
    binary: false,
    loaded: true,
    tooLarge: false,
    loadError: undefined,
  };
}

export function unloadCommitDiffFile(file: CommitDiffFile): CommitDiffFile {
  if (file.binary || file.tooLarge) return file;
  return {
    ...file,
    original: "",
    modified: "",
    loaded: false,
    loadError: undefined,
  };
}

/** 视口外的已读正文丢掉，避免大提交把整份对照留在内存里。 */
export function trimCommitDiffFiles(
  files: CommitDiffFile[],
  keepPaths: Iterable<string>,
  retain = MULTI_DIFF_RETAIN,
): CommitDiffFile[] {
  const keep = new Set(keepPaths);
  const loaded = files.filter((file) => file.loaded && !file.binary && !file.tooLarge);
  if (loaded.length <= retain) return files;
  let extra = loaded.length - retain;
  return files.map((file) => {
    if (extra <= 0) return file;
    if (!file.loaded || file.binary || file.tooLarge || keep.has(file.path)) return file;
    extra -= 1;
    return unloadCommitDiffFile(file);
  });
}

export function commitDiffFileReady(file: CommitDiffFile) {
  return file.loaded !== false;
}

function lineCount(text: string) {
  if (!text) return 0;
  let lines = 1;
  for (let i = 0; i < text.length; i += 1) {
    if (text.charCodeAt(i) === 10) lines += 1;
  }
  return lines;
}
