/**
 * 复制文本。HTTP 访问的网页设备不是安全上下文，没有 `navigator.clipboard`，
 * 退回隐藏 textarea + `execCommand("copy")`（须在用户手势里调用）。失败时抛错。
 */
export async function copyText(text: string): Promise<void> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return;
    }
  } catch {
    // 权限被拒或文档未聚焦时继续走降级
  }
  copyWithTextarea(text);
}

function copyWithTextarea(text: string) {
  const previous = document.activeElement as HTMLElement | null;
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.top = "0";
  area.style.left = "0";
  area.style.opacity = "0";
  area.style.pointerEvents = "none";
  document.body.append(area);
  area.select();
  area.setSelectionRange(0, text.length);
  try {
    if (!document.execCommand("copy")) throw new Error("copy command rejected");
  } finally {
    area.remove();
    previous?.focus?.();
  }
}

/** 能否主动读剪贴板；不能时隐藏「粘贴」类按钮，系统粘贴事件不受影响 */
export function canReadClipboard(): boolean {
  return typeof navigator !== "undefined" && Boolean(navigator.clipboard?.readText);
}
