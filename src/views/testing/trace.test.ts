import { expect, it } from "vitest";
import { fresh, type Run } from "./runner";
import { diff, explore, stableLines, trace } from "./trace";
function sample(): Run {
  return {
    id: "test",
    device: "avd:demo",
    time: 1,
    plan: { ...fresh(), target: "com.example.test", platform: "android" },
    status: "完成",
    issues: [],
    steps: [
      {
        id: "a",
        tree: '- @e1 button "删除" centre=(50,50)\n- @e2 button "编辑" centre=(50,100) id=edit',
        action: "open",
        logs: [],
      },
      {
        id: "b",
        tree: "Editor",
        action: "click @e2",
        logs: [],
        check: "expect 保存",
      },
    ],
  };
}
it("binds a visible checkpoint to its previous action using a stable resource id", () => {
  const r = sample();
  r.plan.steps = stableLines(r).join("\n");
  const step = trace(r).steps[1];
  expect(step.action).toEqual({ kind: "tapOn", target: { id: "edit" } });
  expect(step.checkpoints).toMatchObject([
    { check: { kind: "visible", target: { text: "保存" } } },
  ]);
  expect(r.steps[1].action).toBe("click @e2");
});
it("avoids destructive controls and previously attempted paths", () => {
  const r = sample();
  r.steps.pop();
  expect(explore(r)).toBe("click @e2");
  r.steps.push({ ...r.steps[0], action: "click @e2" });
  expect(explore(r)).toBe("");
});
it("distinguishes missing pages from newly observed pages", () => {
  const a = sample(),
    b = sample();
  b.steps[1].tree = "Settings";
  expect(diff(a, b).screens).toMatchObject({
    added: ["Settings"],
    missing: ["Editor"],
  });
});
