import { expect, it } from "vitest";
import { consoleParts, terminalText, networkFields, visibleCount } from "./playback-log";
it("reveals tied timestamps together and removes later entries on rewind", () => {
  const events = [100, 150, 150, 300].map(timestamp => ({ timestamp, message: "", channel: "console" }));
  expect([0, 100, 150, 500, 140, 0].map(t => visibleCount(events, t))).toEqual([0, 1, 3, 4, 1, 0]);
});
it("reads HTTP responses and transport failures from saved recordings", () => {
  expect(networkFields("200 GET https://example.test/api/users 31ms fetch"))
    .toMatchObject({ name: "users", method: "GET", status: "200", duration: "31ms", type: "fetch", failed: false });
  expect(networkFields("net::ERR_FAILED POST https://example.test/api 5ms xhr").failed).toBe(true);
  expect(networkFields("404 GET https://example.test/a 7ms image").failed).toBe(true);
});
it("decodes full and truncated tool envelopes without duplicating icon glyphs or output", () => {
  const stdout = '首页\n\ue600账户 "查询"';
  const raw = JSON.stringify({ success: { stdout, stderr: "", interleavedOutput: stdout } });
  expect(terminalText(raw)).toBe('首页\n账户 "查询"');
  expect(terminalText(raw.slice(0, raw.indexOf(',"stderr"')))).toBe('首页\n账户 "查询"');
  expect(terminalText("C:\\new")).toBe("C:\\new");
});
it("renders styled spans and keeps console objects expandable without loading external styles", () => {
  const obj = { nested: { value: 42 } };
  const parts = consoleParts(["%cInfo%c %o", "color:red;position:fixed;background:url(https://example.test)", "", obj]);
  expect(parts[0]).toEqual({ value: "Info", style: { color: "red" } });
  expect(parts.at(-1)).toEqual({ value: obj, style: {} });
});
