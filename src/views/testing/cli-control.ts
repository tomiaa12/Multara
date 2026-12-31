import { toRaw } from "vue";
import { invoke } from "../../services/dev-backend";
import { listHostDevices } from "../../services/backend";
import {
  cancel, enqueue, fresh, linkedScreens, load, releaseStagedBatch, save, state, validate,
  type Plan, type Run,
} from "./runner";

export type TestCommand = {
  method: string;
  args: { id?: string; project?: string; changes?: Partial<Plan>; operationId?: string };
  project?: string | null;
  agentId: string;
};

const editable = [
  "name", "target", "project", "platform", "goal", "agentId", "devices", "personas",
  "engine", "repeat", "timeout",
] as const;

const runStates: Record<string, string> = {
  排队: "queued", 准备: "preparing", 构建中: "building", 运行中: "running",
  回归中: "running", 暂停中: "pausing", 暂停: "paused", 取消中: "cancelling",
  清理中: "cleaning", 完成: "completed", 失败: "failed", 已取消: "cancelled",
  中断: "interrupted", 受阻: "blocked", 待复核: "needs_review",
};

function getPlan(id?: string) {
  const plan = state.plans.find((item) => item.id === id);
  if (!plan) throw Error(`Test configuration not found: ${id ?? ""}`);
  return plan;
}

function getRun(id?: string) {
  const run = state.runs.find((item) => item.id === id);
  if (!run) throw Error(`Test run not found: ${id ?? ""}`);
  return run;
}

function configuration(base: Plan, changes: Partial<Plan> = {}, creating = false): Plan {
  const values = Object.fromEntries(editable.flatMap((key) =>
    Object.hasOwn(changes, key) ? [[key, changes[key]]] : [],
  ));
  const plan = { ...base, ...values };
  if (!plan.name.trim()) throw Error("A test name is required.");
  if (!["web", "android", "ios"].includes(plan.platform)) throw Error("Platform must be web, android, or ios.");
  if (creating && !plan.goal.trim()) throw Error("Use --goal or --goal-file to describe the test.");
  if (plan.platform === "web" && !["", "chromium", "webkit"].includes(plan.engine)) {
    throw Error("Browser engine must be chromium or webkit.");
  }
  if (plan.personas.some((id) => !state.personas.some((persona) => persona.id === id && persona.platform === plan.platform))) {
    throw Error("A tester persona is unknown or belongs to a different platform.");
  }
  validate(plan);
  return plan;
}

function runSummary(run: Run) {
  return {
    runId: run.id, testId: run.plan.id, batchId: run.batchId ?? null,
    name: run.plan.name, device: run.device, personaId: run.persona?.id ?? null,
    status: runStates[run.status] ?? "unknown", statusLabel: run.status,
    createdAt: run.time, startedAt: run.started ?? null,
    endedAt: run.end ?? null, active: !run.end, error: run.error ?? null, stepCount: run.steps.length,
  };
}

function report(run: Run) {
  return {
    ...runSummary(run),
    reportStatus: run.report?.trim() || run.findings?.length || run.issues.length
      ? "available" : run.end ? "unavailable" : "pending",
    report: run.report ?? "",
    findings: (run.findings ?? []).map((finding) => ({
      ...finding, evidence: linkedScreens(finding, run.steps).map((index) => ({
        stepId: run.steps[index].id, action: run.steps[index].action,
      })),
    })),
    issues: run.issues,
    steps: run.steps.map(({ id, action, note }) => ({ stepId: id, action, note })),
  };
}

async function mutate(command: TestCommand) {
  const { method, args } = command;
  const key = args.operationId ? JSON.stringify([command.agentId, method, args.operationId]) : "";
  const signature = JSON.stringify([args.id, args.changes, method === "create" ? command.project : null]);
  const receipt = key && state.cliReceipts.find((item) => item.key === key);
  if (receipt) {
    if (receipt.signature !== signature) throw Error("--request-id was already used with different parameters.");
    return receipt.value;
  }

  let changedPlan: Plan | undefined;
  let previousPlan: Plan | undefined;
  let batchId: string | undefined;
  let value: unknown;
  if (method === "run") {
    const plan = { ...getPlan(args.id) };
    validate(plan);
    if (plan.platform !== "web") {
      const { devices } = await listHostDevices();
      if (plan.devices.some((id) => !devices.some((device) =>
        device.id === id && device.platform === plan.platform && device.state === "booted",
      ))) throw Error("One or more selected devices are offline or not booted.");
    }
    await invoke("test_environment", { plan });
    const queued = enqueue(plan, true);
    batchId = queued.batchId;
    value = { testId: plan.id, ...queued };
  } else if (method === "create") {
    const plan = configuration({ ...fresh(), project: command.project ?? "", engine: "chromium" }, args.changes, true);
    state.plans = [plan, ...state.plans];
    changedPlan = plan;
    value = { testId: plan.id, plan };
  } else {
    const previous = getPlan(args.id);
    if (!args.changes || !Object.keys(args.changes).length) throw Error("Specify at least one field to update.");
    const plan = configuration(previous, args.changes);
    state.plans = state.plans.map((item) => item.id === plan.id ? plan : item);
    changedPlan = plan;
    previousPlan = previous;
    value = { testId: plan.id, plan };
  }
  if (key) state.cliReceipts.push({ key, signature, value });
  try {
    await save();
  } catch (error) {
    if (batchId) releaseStagedBatch(batchId, false);
    else if (changedPlan) {
      const updated = changedPlan;
      const index = state.plans.findIndex((plan) => plan.id === updated.id);
      if (index !== -1 && toRaw(state.plans[index]) === updated) {
        if (previousPlan) state.plans.splice(index, 1, previousPlan);
        else state.plans.splice(index, 1);
      }
    }
    if (key) state.cliReceipts = state.cliReceipts.filter((item) => item.key !== key);
    void save().catch(() => undefined);
    throw error;
  }
  if (batchId) releaseStagedBatch(batchId, true);
  return value;
}

export async function executeTestCommand(command: TestCommand) {
  await load();
  if (!state.ready) throw Error(state.error || "The desktop test runner is unavailable.");
  const { method, args } = command;
  switch (method) {
    case "create":
    case "update":
    case "run":
      return mutate(command);
    case "list":
      return state.plans.filter((plan) => args.project == null || plan.project === args.project)
        .map((plan) => ({ ...plan, testId: plan.id }));
    case "get": {
      const plan = getPlan(args.id);
      return { testId: plan.id, plan };
    }
    case "runs":
      getPlan(args.id);
      return state.runs.filter((run) => run.plan.id === args.id).map(runSummary);
    case "status":
      return runSummary(getRun(args.id));
    case "report":
      return report(getRun(args.id));
    case "cancel": {
      const run = getRun(args.id);
      if (!run.end && !["取消中", "清理中"].includes(run.status)) {
        cancel(run);
        await save();
      }
      return runSummary(run);
    }
    default:
      throw Error(`Unknown test command: ${method}`);
  }
}
