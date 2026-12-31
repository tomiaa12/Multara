import { expect, test } from "vitest";
import { skillReport } from "./skill-report";

test("renders a skill-provided table without interpreting cells as Markdown", () => {
  const display = { type: "table", columns: ["Name", "Status"], rows: [["A|B", "OK"]],
    notes: ["Done"], links: [{ label: "bad", url: "javascript:alert(1)" }] };
  const text = skillReport(JSON.stringify({ ok: true, display }));
  expect(text).toContain("| A\\|B | OK |");
  expect(text).toContain("- Done");
  expect(text).not.toContain("javascript:");
});

test("leaves partial JSON, unknown schemas and malformed tables intact", () => {
  for (const s of ['{"ok":true}', '{"display":', '{"ok":true,"display":{"type":"chart"}}',
    '{"ok":true,"display":{"type":"table","columns":["A"],"rows":[[]]}}']) {
    expect(skillReport(s)).toBe(s);
  }
});
