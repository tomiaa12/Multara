const TITLE_PREVIEW_LINES = 3;

export function clipboardLineCount(text: string): number {
  if (!text) return 0;
  return text.split(/\r\n|\r|\n/).length;
}

/** 系统剪贴板多行纯文本（至少两行）才收成芯片。 */
export function isMultilineClipboardText(text: string): boolean {
  return clipboardLineCount(text) >= 2;
}

/** 芯片从域名开始显示，协议不出现；过长由样式在末尾省略。 */
export function linkChipLabel(url: string): string {
  try {
    const parsed = new URL(url);
    const host = parsed.hostname.replace(/^www\./, "");
    const path = `${parsed.pathname}${parsed.search}${parsed.hash}`;
    const rest = path === "/" ? "" : path;
    return `${host}${rest}`;
  } catch {
    return url.replace(/^https?:\/\//, "");
  }
}

/** 整段粘贴只有一个 http(s) 链接时，收成链接芯片。 */
export function pastedWebLink(text: string): string | null {
  let value = text.trim();
  const wrapped = value.match(/^<([^>\s]+)>$/) ?? value.match(/^["']([^"'\s]+)["']$/);
  if (wrapped?.[1]) value = wrapped[1].trim();
  if (!value || /\s/.test(value)) return null;
  try {
    const url = new URL(value);
    if (url.protocol !== "http:" && url.protocol !== "https:") return null;
    if (!url.hostname) return null;
    return value;
  } catch {
    return null;
  }
}

/** 除第一行外的行数，对齐 Claude 的 +N lines。 */
export function pastedExtraLineCount(text: string): number {
  return Math.max(0, clipboardLineCount(text) - 1);
}

export function pastedTextChipTitle(text: string): string {
  const lines = text.split(/\r\n|\r|\n/);
  const preview = lines.slice(0, TITLE_PREVIEW_LINES).join("\n");
  if (lines.length <= TITLE_PREVIEW_LINES) return preview;
  return `${preview}\n…`;
}

export function nextPasteChipIndex(root: HTMLElement | null): number {
  if (!root) return 1;
  return root.querySelectorAll('.composer-chip[data-chip-kind="paste"]').length + 1;
}