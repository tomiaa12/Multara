export type EditorEol = "LF" | "CRLF";

/** Git 与工作区比对前统一换行，避免 CRLF/LF 单独差异画出整文件 gutter。 */
export function normalizeEolForCompare(content: string): string {
  return content.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
}

export function detectEol(content: string): EditorEol {
  return content.includes("\r\n") ? "CRLF" : "LF";
}

export function convertEol(content: string, eol: EditorEol): string {
  const normalized = content.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  return eol === "CRLF" ? normalized.replace(/\n/g, "\r\n") : normalized;
}

export function indentLabel(insertSpaces: boolean, tabSize: number): string {
  return insertSpaces ? `空格: ${tabSize}` : `Tab 大小: ${tabSize}`;
}

const INDENT_SAMPLE_LINES = 80;

export function detectIndent(content: string): { insertSpaces: boolean; tabSize: number } {
  const lines = content.split(/\r?\n/, INDENT_SAMPLE_LINES);
  let tabs = 0;
  let spaces2 = 0;
  let spaces4 = 0;
  for (const line of lines) {
    if (line.startsWith("\t")) tabs += 1;
    else if (/^ {4}/.test(line)) spaces4 += 1;
    else if (/^ {2}/.test(line)) spaces2 += 1;
  }
  if (tabs > spaces2 && tabs > spaces4) return { insertSpaces: false, tabSize: 4 };
  if (spaces2 > spaces4) return { insertSpaces: true, tabSize: 2 };
  return { insertSpaces: true, tabSize: 4 };
}
