import { beforeEach, expect, it, vi } from "vitest";
import { executeTestCommand, type TestCommand } from "./cli-control";
import { state } from "./runner";
import { invoke } from "../../services/dev-backend";

vi.mock("../../services/dev-backend", () => ({
  inTauri: () => true,
  invoke: vi.fn(async (command: string) => {
    if (command === "test_environment" || command === "test_data") return null;
    throw Error(`Unexpected backend call: ${command}`);
  }),
}));

beforeEach(() => {
  state.ready = true;
  state.plans = [];
  state.runs = [];
  state.cliReceipts = [];
  state.concurrency = 0;
  vi.mocked(invoke).mockClear();
});

function call(method: string, args: TestCommand["args"] = {}) {
  return executeTestCommand({ method, args, agentId: "qa", project: "project-1" });
}

it("creates and updates the same configuration the desktop shows, with idempotent creates", async () => {
  const args = {
    changes: { name: "Login", platform: "web", target: "http://localhost:3000", goal: "Open the login form" },
    operationId: "create-login",
  };
  const first = await call("create", args);
  expect(await call("create", args)).toEqual(first);
  expect(state.plans).toHaveLength(1);
  const [plan] = state.plans;
  expect(plan.project).toBe("project-1");
  await expect(call("create", { ...args, changes: { ...args.changes, name: "Other" } })).rejects.toThrow("--request-id");
  await call("update", { id: plan.id, changes: { goal: "Check validation messages" } });
  expect(await call("get", { id: plan.id })).toMatchObject({
    testId: plan.id, plan: { goal: "Check validation messages", name: "Login" },
  });
  expect(await call("list", { project: "different-project" })).toEqual([]);
});

it("enqueues once, retains the run snapshot, and reports status and evidence", async () => {
  await call("create", { changes: { name: "Login", target: "http://localhost:3000", goal: "Open login" } });
  const [plan] = state.plans;
  const args = { id: plan.id, operationId: "run-login" };
  const queued = await call("run", args);
  expect(await call("run", args)).toEqual(queued);
  expect(vi.mocked(invoke).mock.calls.filter(([name]) => name === "test_environment")).toHaveLength(1);
  const [run] = state.runs;
  expect(await call("runs", { id: plan.id })).toMatchObject([{ runId: run.id, status: "queued" }]);
  expect(await call("report", { id: run.id })).toMatchObject({ reportStatus: "pending" });
  await call("update", { id: plan.id, changes: { goal: "Different goal" } });
  expect(run.plan.goal).toBe("Open login");
  await expect(call("cancel", { id: run.id })).resolves.toMatchObject({ status: "cancelled", active: false });
  run.steps.push({ id: "shot-1", action: "01.png", tree: "", logs: [] });
  run.findings = [{ title: "Missing validation", severity: "major", screens: [1] }];
  expect(await call("report", { id: run.id })).toMatchObject({
    reportStatus: "available", findings: [{ title: "Missing validation", evidence: [{ stepId: "shot-1" }] }],
  });
});
