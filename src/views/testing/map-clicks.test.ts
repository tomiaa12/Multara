import { expect, it } from "vitest";
import type { Run } from "./runner";
import { mapClicks } from "./map-clicks";

function history(action: string, status = "success", click?: object) {
  return {
    device: "web", id: "a",
    steps: [
      { id: "before", action: "01.png", tree: "" },
      { id: "extra", action: "extra.png" },
      { id: "after", action: "02.png", click },
    ],
    timeline: [
      { eventType: "tool_use", callId: "x", input: { command: "multara web " + action } },
      { eventType: "tool_result", callId: "x", status, output: '{"output":"Screenshot: 02.png (800x600 CSS px)' },
    ],
  } as unknown as Run;
}

it("uses recorded source coordinates once even with a legacy transcript", () => {
  const run = history("tap web:a 400 150", "success", { source: "01.png", point: [0.1, 0.2] });
  expect([...mapClicks(run)]).toEqual([["before", { point: [0.1, 0.2] }]]);
});

it("recovers legacy taps and counts unresolved clicks without inventing positions", () => {
  expect(mapClicks(history("tap web:a 400 150")).get("before")?.point).toEqual([0.5, 0.25]);
  expect([...mapClicks(history("click web:a @e3"))]).toEqual([["before", { point: undefined }]]);
});

it("excludes failures, unrelated sessions and swipes", () => {
  expect(mapClicks(history("click web:a @e3", "error")).size).toBe(0);
  expect(mapClicks(history("click web:b @e3")).size).toBe(0);
  expect(mapClicks(history("swipe web:a 10 20 30 40")).size).toBe(0);
});
