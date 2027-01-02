import { fresh, type Plan } from "./runner";
import { tt } from "./words";

export function modeLabel(mode: string) {
  if (mode === "AGENT_BRIEF.md") return tt("AI 自主测试");
  if (mode === "机器人 + AI") return tt("机器人") + " + AI";
  return tt(mode);
}

export function defaultsFor(plan: Plan, project: string, personas: string[]) {
  return {
    ...fresh(), project, personas, platform: plan.platform, devices: plan.devices,
    id: plan.id, target: plan.target, goal: plan.goal, name: plan.name,
    version: plan.version, record: plan.record, agentId: plan.agentId,
  };
}

export function changedSettings(plan: Plan, defaults: Plan) {
  const groups: (keyof Plan)[][] = [
    ["project"], ["mode"], ["repeat"], ["personas"], ["steps"],
  ];
  if (plan.platform === "web") groups.push(["width", "height"], ["engine"], ["offline"], ["blocks"]);
  else groups.push(["command", "package", "root"], ["theme"], ["font"]);
  if (plan.mode.startsWith("机器人")) groups.push(["limit"]);
  if (plan.mode === "ECR") groups.push(["ecr"]);
  return groups.filter(keys => keys.some(key => JSON.stringify(plan[key]) !== JSON.stringify(defaults[key]))).length;
}
