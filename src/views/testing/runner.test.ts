import { expect, it, vi } from "vitest";
import { cancel, enqueue, fresh, state } from "./runner";

const work = vi.hoisted(() => [] as string[]);
const release = vi.hoisted(() => [] as (() => void)[]);
const adviceAgents=vi.hoisted(()=>[] as string[]);
const outcomes = vi.hoisted(() => [] as string[]);
vi.mock("../../services/dev-backend", () => ({
  inTauri: () => true,
  invoke: async (cmd: string, args: { id: string;agentId?:string }) => {
    if (cmd === "test_data") return null;
    if (cmd === "test_lease") return true;
    if (cmd === "test_drive") {
      adviceAgents.push(args.agentId!);
      return { report: "done", findings: outcomes.shift() || "", shots: [] };
    }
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

it("keeps blocked and unverified goals out of completed runs and product issues", async () => {
  for (const result of [{ outcome: "blocked", reason: "locator" }, { outcome: "passed", evidence: ["03"] }, {}]) {
    outcomes.push(JSON.stringify(result));
    const count = release.length;
    enqueue({ ...fresh(), goal: "login", target: "example.app", platform: "android", devices: ["a"] });
    await vi.waitFor(() => expect(release.length).toBe(count + 1));
    release[count]();
    await vi.waitFor(() => expect(state.runs[0].status).toBe("受阻"));
    expect(state.runs[0].issues).toHaveLength(0);
    expect(state.runs[0].error).toBeTruthy();
  }
});
