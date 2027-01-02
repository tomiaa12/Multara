import { expect, it, vi } from "vitest";
import { cancel, enqueue, fresh, state } from "./runner";

const webOpens = vi.hoisted(() => [] as { record?: boolean; recorder?: string }[]);
const work = vi.hoisted(() => [] as string[]);
const release = vi.hoisted(() => [] as (() => void)[]);
const adviceAgents=vi.hoisted(()=>[] as string[]);
const outcomes = vi.hoisted(() => [] as string[]);
const hangDrive = vi.hoisted(() => ({ on: false }));
const diskReport = vi.hoisted(() => ({ on: false }));
vi.mock("../../services/dev-backend", () => ({
  inTauri: () => true,
  invoke: async (cmd: string, args: { id: string;agentId?:string; action?: { op: string; record?: boolean; recorder?: string } }) => {
    if (cmd === "test_step" && args.id.startsWith("web:")) {
      if (args.action?.op === "open") webOpens.push(args.action);
      return { image: "PNG", tree: "home", logs: [], video: args.action?.record ? "page@abc.webm" : undefined };
    }
    if (cmd === "test_step" && args.action?.op === "record") return { video: "capture.mp4" };
    if (cmd === "test_step" && args.action?.op === "stopRecord") return {};
    if (cmd === "test_data") return null;
    if (cmd === "test_lease") return true;
    if (cmd === "test_drive") {
      adviceAgents.push(args.agentId!);
      if (hangDrive.on) return new Promise(() => {});
      const findings = outcomes.shift();
      if (findings === "__empty__") return { report: "", findings: "", shots: [] };
      return { report: "done", findings: findings || "", shots: [] };
    }
    if (cmd === "test_drive_busy") return hangDrive.on;
    if (cmd === "test_report")
      return diskReport.on
        ? { report: "done", findings: "", text: "" }
        : { report: "", findings: "", text: "" };
    if (cmd === "test_stop") return null;
    if (cmd === "test_shots") return [];
    if (cmd === "test_advice") {
      adviceAgents.push(args.agentId!);
      return JSON.stringify({ report: "done", next: "" });
    }
    work.push(args.id);
    await new Promise<void>((resolve) => release.push(resolve));
    return { image: "PNG", tree: "home", logs: [] };
  },
}));

it("serializes one device, skips a cancelled waiter and allows another device to progress", async () => {
  const plan = {
    ...fresh(),
    mode: "步骤",
    target: "example.app",
    platform: "android",
    devices: ["a"],
  };
  enqueue(plan);
  enqueue(plan);
  cancel(state.runs[0]);
  enqueue({ ...plan, steps: "expect missing" });
  enqueue({ ...plan, devices: ["b"] });
  await vi.waitFor(() => expect(work).toEqual(["a", "b"]));
  release[1]();
  await vi.waitFor(() => expect(state.runs[0].status).toBe("完成"));
  expect(state.runs[0].video).toBe("capture.mp4");
  expect(work).toHaveLength(2);
  release[0]();
  await vi.waitFor(() => expect(work).toHaveLength(3));
  release[2]();
  await vi.waitFor(() => expect(work).toHaveLength(4));
  release[3]();
  await vi.waitFor(() => expect(state.runs[1].status).toBe("失败"));
  expect(state.runs[1].steps).toHaveLength(2);
  expect(state.runs[2].status).toBe("已取消");
});

it("passes the selected agent to QA analysis and defaults to miku",async()=>{
  for(const agentId of ["reviewer",undefined]){
    const count=release.length;
    const plan={...fresh(),target:"example.app",platform:"android",devices:["a"],...(agentId?{agentId}:{})};
    enqueue(plan);
    await vi.waitFor(()=>expect(release.length).toBe(count+1));
    release[count]();
    await vi.waitFor(()=>expect(state.runs[0].status).toBe("完成"));
  }
  expect(adviceAgents).toEqual(["reviewer","miku"]);
});

it("finishes a tester run when the agent writes findings, even if a step was blocked", async () => {
  for (const result of [
    { score: 4, issues: [{ title: "Login stayed blocked", severity: "major", screens: ["01"] }] },
    { score: 7, issues: [] },
    { outcome: "blocked", reason: "locator", issues: [] },
  ]) {
    outcomes.push(JSON.stringify(result));
    const count = release.length;
    enqueue({ ...fresh(), goal: "login", target: "example.app", platform: "android", devices: ["a"] });
    await vi.waitFor(() => expect(release.length).toBe(count + 1));
    release[count]();
    await vi.waitFor(() => expect(state.runs[0].status).toBe("完成"));
    expect(state.runs[0].error).toBeFalsy();
  }
  expect(state.runs.find((run) => run.issues.some((issue) => issue.text === "Login stayed blocked"))).toBeTruthy();
});

it("ignores an old timeout and keeps the agent running until cancelled", async () => {
  hangDrive.on = true;
  try {
    const count = release.length;
    const legacyPlan = { ...fresh(), goal: "login", target: "example.app",
      platform: "android", devices: ["a"], timeout: 1 };
    enqueue(legacyPlan);
    await vi.waitFor(() => expect(release.length).toBe(count + 1));
    release[count]();
    await vi.waitFor(() => expect(state.runs[0].status).toBe("运行中"));
    state.runs[0].started = Date.now() - 86400000;
    await new Promise(resolve => setTimeout(resolve, 550));
    expect(state.runs[0].status).toBe("运行中");
    cancel(state.runs[0]);
    await vi.waitFor(() => expect(state.runs[0].status).toBe("已取消"));
  } finally {
    hangDrive.on = false;
  }
});

it("finishes a tester run from disk when drive stays pending after the agent exits", async () => {
  hangDrive.on = true;
  diskReport.on = true;
  try {
    const count = release.length;
    enqueue({
      ...fresh(),
      goal: "login",
      target: "example.app",
      platform: "android",
      devices: ["a"],
    });
    await vi.waitFor(() => expect(release.length).toBe(count + 1));
    release[count]();
    await vi.waitFor(() => expect(state.runs[0].status).toBe("运行中"));
    hangDrive.on = false;
    await vi.waitFor(() => expect(state.runs[0].status).toBe("完成"), {
      timeout: 4000,
    });
    expect(state.runs[0].report).toBe("done");
    expect(state.runs[0].error).toBeFalsy();
  } finally {
    diskReport.on = false;
    hangDrive.on = false;
  }
});

it("fails a tester run that wrote neither a report nor findings", async () => {
  outcomes.push("__empty__");
  const count = release.length;
  enqueue({ ...fresh(), goal: "login", target: "example.app", platform: "android", devices: ["a"] });
  await vi.waitFor(() => expect(release.length).toBe(count + 1));
  release[count]();
  await vi.waitFor(() => expect(state.runs[0].status).toBe("失败"));
  expect(state.runs[0].error).toBeTruthy();
});

it("enables both web recordings by default and disables both on opt-out", async () => {
  const plan = { ...fresh(), mode: "步骤", target: "https://example.test" };
  enqueue(plan);
  await vi.waitFor(() => expect(state.runs[0].status).toBe("完成"));
  expect(webOpens[0].record).toBe(true);
  expect(webOpens[0].recorder).toContain("rrweb");
  expect(state.runs[0].video).toBe("page@abc.webm");
  enqueue({ ...plan, record: false });
  await vi.waitFor(() => expect(state.runs[0].status).toBe("完成"));
  expect(webOpens[1].record).toBe(false);
  expect(webOpens[1].recorder).toBeUndefined();
  expect(state.runs[0].video).toBeUndefined();
});
