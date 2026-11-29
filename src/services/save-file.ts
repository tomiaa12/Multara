import { save, type DialogFilter } from "@tauri-apps/plugin-dialog";
import { inTauri } from "./runtime-env";

/** Safari 在 click 之后才开始读 Blob，过早回收会下载到空文件 */
const REVOKE_DELAY_MS = 1000;

export type SaveFileOptions = {
  title?: string;
  filters?: DialogFilter[];
  /** 桌面端把内容写到用户选的路径（各导出各有自己的后端命令） */
  write: (path: string, contents: string) => Promise<void>;
};

function downloadText(name: string, contents: string) {
  const url = URL.createObjectURL(new Blob([contents], { type: "application/octet-stream" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.style.display = "none";
  document.body.append(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), REVOKE_DELAY_MS);
}

/**
 * 导出文件：桌面弹系统保存框后写入所选路径；网页设备与浏览器预览没有本机路径，改为浏览器下载。
 * 返回保存位置（浏览器下载时为文件名），用户取消为 null。
 */
export async function saveFile(name: string, contents: string, options: SaveFileOptions): Promise<string | null> {
  if (!inTauri()) {
    downloadText(name, contents);
    return name;
  }
  const path = await save({ title: options.title, defaultPath: name, filters: options.filters });
  if (!path) return null;
  await options.write(path, contents);
  return path;
}
