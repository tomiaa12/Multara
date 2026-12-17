/** Cursor 在回合结束后追加的 HTTP/2 心跳超时，不是回答的一部分。 */
const PING_TIMEOUT_NOTICE = /(?:^|\n)[ \t]*Error:\s*RetriableError:\s*\[unavailable\]\s*PING timed out\s*$/;

export function stripPingTimeoutNotice(text: string): string {
  const match = PING_TIMEOUT_NOTICE.exec(text);
  if (!match) return text;
  const stripped = text.slice(0, match.index).replace(/[ \t\n\r]+$/, "");
  return stripped.trim() ? stripped : text;
}

export function applyAssistantChunk(
  current: string,
  chunk: string,
  options: { replace?: boolean; completed?: boolean } = {},
): string {
  const next = options.completed || options.replace ? chunk : current ? `${current}${chunk}` : chunk;
  return stripPingTimeoutNotice(next);
}

export function liveAssistantText(
  items: Array<{ eventType: string; content?: string | null; replacesFinalText?: boolean }>,
): string {
  const texts = items.filter((item) => item.eventType === "text" && item.content);
  if (!texts.length) return "";
  let start = 0;
  for (let index = texts.length - 1; index >= 0; index -= 1) {
    if (texts[index]?.replacesFinalText) {
      start = index;
      break;
    }
  }
  return stripPingTimeoutNotice(
    texts
      .slice(start)
      .map((item) => item.content ?? "")
      .join(""),
  );
}
