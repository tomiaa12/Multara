import { describe, expect, test } from "vitest";
import {
  classifyClipboardEntry,
  decodeDroppedFileUrl,
  listOsDroppedEntries,
  osPathEntries,
  preferDroppedFolders,
  readWorkspaceFileDragData,
  resolvePathInWorkspaces,
} from "./workspace-file-drag";

describe("preferDroppedFolders", () => {
  test("keeps files when no folder was dropped", () => {
    expect(
      preferDroppedFolders([
        { path: "/repo/a.md", name: "a.md" },
        { path: "/repo/b.ts", name: "b.ts", isDirectory: false },
      ]),
    ).toEqual([
      { path: "/repo/a.md", name: "a.md" },
      { path: "/repo/b.ts", name: "b.ts", isDirectory: false },
    ]);
  });

  test("drops files that already sit inside a dropped folder", () => {
    expect(
      preferDroppedFolders([
        { path: "/repo/src", name: "src", isDirectory: true },
        { path: "/repo/src/app.ts", name: "app.ts", isDirectory: false },
        { path: "/repo/readme.md", name: "readme.md", isDirectory: false },
      ]),
    ).toEqual([
      { path: "/repo/src", name: "src", isDirectory: true },
      { path: "/repo/readme.md", name: "readme.md", isDirectory: false },
    ]);
  });

  test("keeps nameless-path files even when a folder is also dropped", () => {
    expect(
      preferDroppedFolders([
        { path: "", name: "docs", isDirectory: true },
        { path: "", name: "note.md", isDirectory: false },
      ]),
    ).toEqual([
      { path: "", name: "docs", isDirectory: true },
      { path: "", name: "note.md", isDirectory: false },
    ]);
  });
});

describe("osPathEntries", () => {
  test("keeps a folder and drops the files the system also listed inside it", () => {
    expect(osPathEntries([
      "/Users/me/Downloads/docs",
      "/Users/me/Downloads/docs/a.md",
      "/Users/me/Downloads/spec.md",
    ])).toEqual([
      { path: "/Users/me/Downloads/docs", name: "docs", isDirectory: true },
      { path: "/Users/me/Downloads/spec.md", name: "spec.md" },
    ]);
  });

  test("treats windows paths the same after normalizing slashes", () => {
    expect(osPathEntries([
      "C:\\work\\src",
      "C:\\work\\src\\app.ts",
    ])).toEqual([
      { path: "C:/work/src", name: "src", isDirectory: true },
    ]);
  });
});

describe("decodeDroppedFileUrl", () => {
  test("reads mac file urls and private prefixes", () => {
    expect(decodeDroppedFileUrl("file:///Users/me/repo/a.md")).toBe("/Users/me/repo/a.md");
    expect(decodeDroppedFileUrl("file:///private/var/folders/xx/a.md")).toBe("/var/folders/xx/a.md");
  });
});

describe("resolvePathInWorkspaces", () => {
  const workspaces = [{ id: "ws", workPath: "/var/folders/xx/work", sourcePath: "/Users/me/repo" }];

  test("matches worktree and source roots", () => {
    expect(resolvePathInWorkspaces("/Users/me/repo/src/app.ts", workspaces)).toEqual({
      workspaceId: "ws",
      path: "src/app.ts",
    });
    expect(resolvePathInWorkspaces("/private/var/folders/xx/work/readme.md", workspaces)).toEqual({
      workspaceId: "ws",
      path: "readme.md",
    });
  });

  test("leaves outside-workspace paths unresolved", () => {
    expect(resolvePathInWorkspaces("/Users/me/Downloads/spec.md", workspaces)).toBeNull();
  });

  test("treats the workspace root itself as the project folder", () => {
    expect(resolvePathInWorkspaces("/Users/me/repo", workspaces)).toEqual({
      workspaceId: "ws",
      path: "",
    });
  });
});

describe("classifyClipboardEntry", () => {
  const workspaces = [{ id: "ws", workPath: "/Users/me/repo", sourcePath: null }];

  test("turns workspace files and the project root into chips", () => {
    expect(classifyClipboardEntry({ path: "/Users/me/repo/src/app.ts", name: "app.ts" }, workspaces)).toEqual({
      kind: "chip",
      workspaceId: "ws",
      path: "src/app.ts",
      isDirectory: false,
    });
    expect(classifyClipboardEntry({ path: "/Users/me/repo", name: "repo", isDirectory: true }, workspaces)).toEqual({
      kind: "chip",
      workspaceId: "ws",
      path: "",
      isDirectory: true,
    });
  });

  test("turns outside files into attachments and keeps outside folders as path refs", () => {
    expect(classifyClipboardEntry({ path: "/Users/me/Downloads/spec.md", name: "spec.md" }, workspaces)).toEqual({
      kind: "attachment",
      path: "/Users/me/Downloads/spec.md",
      name: "spec.md",
    });
    expect(classifyClipboardEntry({ path: "/Users/me/Downloads/docs", name: "docs", isDirectory: true }, workspaces)).toEqual({
      kind: "folder",
      path: "/Users/me/Downloads/docs",
      name: "docs",
    });
  });
});

describe("readWorkspaceFileDragData", () => {
  test("keeps an empty path for the project root", () => {
    const data = {
      getData: () => JSON.stringify({ workspaceId: "ws", path: "", isDirectory: true }),
    } as unknown as DataTransfer;
    expect(readWorkspaceFileDragData(data)).toEqual({
      workspaceId: "ws",
      path: "",
      isDirectory: true,
    });
  });
});

function droppedData(files: File[], uriList = "") {
  const items = files.map((file) => ({
    getAsFile: () => file,
    webkitGetAsEntry: () => null,
  }));
  return {
    files,
    items,
    getData: (type: string) => (type === "text/uri-list" ? uriList : ""),
    types: ["Files"],
  } as unknown as DataTransfer;
}

describe("listOsDroppedEntries", () => {
  test("keeps files that have no native path so their content can still be read", () => {
    const file = new File(["# 大纲"], "spec.md", { type: "text/markdown" });
    const entries = listOsDroppedEntries(droppedData([file]));
    expect(entries).toHaveLength(1);
    expect(entries[0]?.path).toBe("");
    expect(entries[0]?.name).toBe("spec.md");
    expect(entries[0]?.file).toBe(file);
  });

  test("fills empty File.path from a file uri list", () => {
    const file = new File(["# 大纲"], "spec.md", { type: "text/markdown" });
    const entries = listOsDroppedEntries(
      droppedData([file], "file:///Users/me/Downloads/spec.md"),
    );
    expect(entries[0]?.path).toBe("/Users/me/Downloads/spec.md");
    expect(entries[0]?.file).toBe(file);
  });

  test("keeps one image when a paste offers both png and tiff", () => {
    const png = new File(["png"], "image.png", { type: "image/png" });
    const tiff = new File(["tiff"], "image.tiff", { type: "image/tiff" });
    const entries = listOsDroppedEntries(droppedData([png, tiff]));
    expect(entries.map((entry) => entry.file?.type)).toEqual(["image/png"]);
  });

  test("leaves pasted text that starts with a slash in the clipboard text", () => {
    const text = "/operation/v1/api/v1/OptionNewActivityInfo?i\n中台权限点补充";
    const data = {
      files: [],
      items: [],
      getData: (type: string) => (type === "text/plain" ? text : ""),
      types: ["text/plain"],
    } as unknown as DataTransfer;
    expect(listOsDroppedEntries(data)).toEqual([]);
  });

  test("does not add a second copy of the same image from extra clipboard items", () => {
    const png = new File(["png"], "image.png", { type: "image/png" });
    const copy = new File(["png"], "image.png", { type: "image/png" });
    const data = {
      files: [png],
      items: [
        { getAsFile: () => png, webkitGetAsEntry: () => null },
        { getAsFile: () => copy, webkitGetAsEntry: () => null },
      ],
      getData: () => "",
      types: ["Files"],
    } as unknown as DataTransfer;
    expect(listOsDroppedEntries(data)).toHaveLength(1);
  });
});
