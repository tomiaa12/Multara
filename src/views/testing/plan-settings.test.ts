import { expect, it } from "vitest";
import { changedSettings, defaultsFor } from "./plan-settings";
import { fresh, validate } from "./runner";

it("resets only advanced fields and groups custom dimensions as one change", () => {
  const plan = { ...fresh(), name: "Login", target: "https://example.test", goal: "Sign in",
    agentId: "tester", project: "p", version: "v2", width: 1250, height: 760, personas: ["a"] };
  const defaults = defaultsFor(plan, "p", ["a"]);
  expect(changedSettings(plan, defaults)).toBe(1);
  expect(defaults).toMatchObject({ ...plan, width: 0, height: 850 });
  expect(changedSettings({ ...plan, offline: true, repeat: 2 }, defaults)).toBe(3);
  expect(() => validate({ ...plan, height: 0 })).toThrow();
});

it("only limits explicit steps in robot modes", () => {
  const plan = { ...fresh(), target: "https://example.test", steps: "snapshot\nback", limit: 1 };
  expect(validate(plan)).toEqual(["snapshot", "back"]);
  expect(validate({ ...plan, mode: "步骤" })).toHaveLength(2);
  expect(() => validate({ ...plan, mode: "机器人", platform: "android", devices: ["local"] })).toThrow();
});

it("keeps the main recording switch independent of advanced settings", () => {
  expect(fresh().record).toBe(true);
  const plan = { ...fresh(), record: false };
  const defaults = defaultsFor(plan, "", []);
  expect(defaults.record).toBe(false);
  expect(changedSettings({ ...plan, record: true }, defaults)).toBe(0);
});
