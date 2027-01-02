export type Entry = { timestamp: number; message: string; channel: string; args?: unknown[] };

// Upper bound includes events at exactly the current playhead, including ties.
export function visibleCount(rows: Entry[], time: number) {
  let low = 0, high = rows.length;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (rows[mid].timestamp <= time) low = mid + 1;
    else high = mid;
  }
  return low;
}

export function networkFields(message: string) {
  const match = message.match(/^(.+?) ([A-Z]+) (https?:\/\/\S+) (\d+ms) (\S+)$/);
  if (!match) return { name: message, url: message, method: "", status: "", duration: "", type: "", failed: false };
  const [, status, method, url, duration, type] = match;
  return { name: url.split("/").pop() || url, url, method, status, duration, type,
    failed: !/^\d+$/.test(status) || Number(status) >= 400 };
}

// Tool results can be clipped mid-string by the timeline storage limit.
export function terminalText(raw: string): string {
  let text = raw;
  if (/^\s*\{\s*"(success|failure|stdout|interleavedOutput|error)"/.test(raw)) {
    try {
      const value = JSON.parse(raw);
      const result = value.success ?? value.failure ?? value;
      if (typeof result === "string") text = result;
      else if (result && typeof result === "object") {
        const output = result.interleavedOutput || [result.stdout, result.stderr].filter(Boolean).join("\n") || result.error || result.message;
        if (typeof output === "string") text = output;
        else if (typeof result.exitCode === "number") text = "exit " + result.exitCode;
      }
    } catch {
      const fields = [...raw.matchAll(/"(stdout|stderr|interleavedOutput)"\s*:\s*"((?:[^"\\]|\\.)*)/g)];
      const parts = fields.map(([, key, body]) => {
        try { return { key, text: JSON.parse('"' + body.replace(/\\u[\da-f]{0,3}$/i, "") + '"') }; }
        catch { return { key, text: body }; }
      });
      text = parts.find(p => p.key === "interleavedOutput")?.text ||
        parts.map(p => p.text).filter(Boolean).join("\n") || raw;
    }
  }
  return text.replace(/[\uE000-\uF8FF]/g, "").replace(/\x1b\[[0-9;]*m/g, "").trim();
}

export function consoleParts(args: unknown[]) {
  const parts: { value: unknown; style: Record<string, string> }[] = [];
  let style: Record<string, string> = {};
  let index = 0;
  function push(value: unknown) { parts.push({ value, style }); }
  if (typeof args[0] === "string") {
    const format = args[0];
    index++;
    let last = 0;
    for (const match of format.matchAll(/%[%csdifOo]/g)) {
      const token = match[0];
      if (token !== "%%" && index >= args.length) break;
      if (match.index > last) push(format.slice(last, match.index));
      last = match.index + 2;
      if (token === "%%") { push("%"); continue; }
      const arg = args[index++];
      if (token === "%c") {
        style = {};
        for (const pair of String(arg).split(";")) {
          const m = pair.trim().match(/^(color|background(?:-color)?|font-weight|font-style|text-decoration)\s*:\s*([\w#.,% ()-]+)$/i);
          if (m && !/url|var\s*\(/i.test(m[2])) style[m[1] === "background" ? "background-color" : m[1]] = m[2];
        }
      } else if (token === "%d" || token === "%i") push(parseInt(String(arg)));
      else if (token === "%f") push(parseFloat(String(arg)));
      else push(arg);
    }
    if (last < format.length) push(format.slice(last));
  }
  style = {};
  for (; index < args.length; index++) {
    if (parts.length) push(" ");
    push(args[index]);
  }
  return parts;
}
