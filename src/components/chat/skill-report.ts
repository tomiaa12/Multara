// Only the visible reply is formatted. Other agents still receive the complete JSON.
export function skillReport(body: string): string {
  if (!body.startsWith("{") || !body.includes('"display"')) return body;
  const cell = (value: unknown) => String(value ?? "")
    .replace(/[\r\n]+/g, " ")
    .replace(/[\\|`*_{}[\]()<>!#~]/g, "\\$&");
  try {
    const { ok, display } = JSON.parse(body);
    if (ok !== true || display?.type !== "table") return body;
    const { title, columns, rows, notes = [], links = [] } = display;
    if (!Array.isArray(columns) || !columns.length || !Array.isArray(rows)
        || !Array.isArray(notes) || !Array.isArray(links)) return body;
    const line = (fields: unknown[]) => "| " + fields.map(cell).join(" | ") + " |";
    const lines = title ? ["**" + cell(title) + "**", ""] : [];
    lines.push(line(columns), line(columns.map(() => "---")));
    for (const row of rows) {
      if (!Array.isArray(row) || row.length !== columns.length) return body;
      lines.push(line(row));
    }
    lines.push("");
    for (const link of links) {
      const url = new URL(link.url);
      if (["https:", "http:"].includes(url.protocol)) {
        lines.push("[" + cell(link.label) + "](<" + url.href + ">)");
      }
    }
    for (const note of notes) lines.push("- " + cell(note));
    return lines.join("\n").trim();
  } catch {
    return body;
  }
}
