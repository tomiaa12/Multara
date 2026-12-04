import type { ChatMessage } from "../../domain/types";
import { resolvedInput } from "../../components/chat/timeline-display";

const HTTP_URL = /https?:\/\/[^\s<>"')\]]+/g;

function pushUrl(value: string, seen: Set<string>, out: string[]) {
  const trimmed = value.trim().replace(/[),.;]+$/g, "");
  if (!/^https?:\/\//.test(trimmed) || seen.has(trimmed)) return;
  seen.add(trimmed);
  out.push(trimmed);
}

function walk(value: unknown, seen: Set<string>, out: string[]) {
  if (typeof value === "string") {
    for (const match of value.match(HTTP_URL) ?? []) pushUrl(match, seen, out);
    return;
  }
  if (Array.isArray(value)) {
    for (const item of value) walk(item, seen, out);
    return;
  }
  if (!value || typeof value !== "object") return;
  for (const item of Object.values(value)) walk(item, seen, out);
}

/** 从已加载时间线的工具输入和结果里收集 http(s) URL，按出现顺序去重。 */
export function inboxBrowserLinks(messages: readonly ChatMessage[] | undefined): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const message of messages ?? []) {
    for (const item of message.timeline ?? []) {
      walk(resolvedInput(item), seen, out);
      walk(item.output, seen, out);
    }
  }
  return out;
}

/** file 地址里的文件名。网页地址返回空字符串。 */
export function fileNameFromFileUrl(url: string): string {
  if (!/^file:\/\//i.test(url)) return "";
  try {
    const name = decodeURIComponent(new URL(url).pathname).split("/").filter(Boolean).pop() || "";
    return name;
  } catch {
    return "";
  }
}

/** 本地 PDF 给内嵌浏览器的 file 地址。空格等字符按路径段编码。 */
export function fileUrlFromPath(path: string): string {
  const normalized = path.replace(/\\/g, "/");
  const absolute = normalized.startsWith("/") ? normalized : `/${normalized}`;
  return `file://${absolute.split("/").map((part) => encodeURIComponent(part)).join("/")}`;
}

/** 地址栏：已有协议的原样使用，否则补上 https。 */
export function normalizeBrowserUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  if (/^(https?|file):\/\//i.test(trimmed)) return trimmed;
  return `https://${trimmed}`;
}

/** 忽略末尾斜杠，避免跳转回写和再次导航互相触发。 */
export function sameBrowserUrl(a: string, b: string): boolean {
  return a.trim().replace(/\/+$/, "") === b.trim().replace(/\/+$/, "");
}
