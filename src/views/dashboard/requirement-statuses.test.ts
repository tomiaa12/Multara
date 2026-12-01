// @vitest-environment node
import { describe, expect, it } from "vitest";
import {
  addRequirementStatus,
  assignRequirementStatus,
  defaultRequirementStatuses,
  parseRequirementStatuses,
  removeRequirementStatus,
  renameRequirementStatus,
  reorderRequirementStatuses,
} from "./requirement-statuses";

describe("requirement statuses", () => {
  it("缺省时带上预设阶段，全部在第一项", () => {
    expect(parseRequirementStatuses(null).items.map((item) => item.id)).toEqual([
      "all",
      "running",
      "developing",
      "testing",
      "acceptance",
      "canary",
      "released",
      "archived",
    ]);
  });

  it("拖动时全部留在第一项，工作中和已归档可以换位", () => {
    const next = reorderRequirementStatuses(defaultRequirementStatuses(), [
      "archived",
      "all",
      "running",
      "released",
    ]);
    expect(next.items.map((item) => item.id).slice(0, 4)).toEqual([
      "all",
      "archived",
      "running",
      "released",
    ]);
  });

  it("默认三项不能改名也不能删，预设可以改名、删除", () => {
    const state = defaultRequirementStatuses();
    expect(renameRequirementStatus(state, "running", "忙").items[1]?.name).toBe("");
    expect(removeRequirementStatus(state, "archived").items.some((item) => item.id === "archived")).toBe(true);
    const renamed = renameRequirementStatus(state, "developing", " 编码中 ");
    expect(renamed.items.find((item) => item.id === "developing")?.name).toBe("编码中");
    const removed = removeRequirementStatus(renamed, "developing");
    expect(removed.items.some((item) => item.id === "developing")).toBe(false);
  });

  it("添加类型，并在删除时清掉需求上的指定状态", () => {
    const added = addRequirementStatus(defaultRequirementStatuses(), "待评审", "custom-1");
    const assigned = assignRequirementStatus(added, "p1", "custom-1");
    expect(assigned.assignments.p1).toBe("custom-1");
    expect(assignRequirementStatus(assigned, "p1", "all").assignments.p1).toBeUndefined();
    const removed = removeRequirementStatus(assignRequirementStatus(added, "p1", "custom-1"), "custom-1");
    expect(removed.assignments.p1).toBeUndefined();
  });

  it("读回时补回被弄丢的默认项，丢掉无效指定", () => {
    const parsed = parseRequirementStatuses(JSON.stringify({
      items: [
        { id: "archived", kind: "archived", name: "不要改" },
        { id: "custom-1", kind: "custom", name: "待评审" },
      ],
      assignments: { p1: "custom-1", p2: "missing", p3: "running" },
    }));
    expect(parsed.items.map((item) => item.id)).toEqual(["all", "running", "archived", "custom-1"]);
    expect(parsed.items.find((item) => item.id === "archived")?.name).toBe("");
    expect(parsed.assignments).toEqual({ p1: "custom-1" });
  });
});
