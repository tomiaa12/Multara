import { describe, expect, it } from "vitest";
import type { Agent } from "../../domain/types";
import { activeMentionQuery, filterCommands, filterMentions, replaceMentionToken } from "./composer-mentions";

function agent(name: string): Agent {
  return {
    id: name,
    name,
    avatar: "",
    description: "",
    instructions: "",
    runtimeId: "",
    model: "",
    maxConcurrentTasks: 1,
    skillIds: [],
    mcpIds: [],
  };
}

describe("composer mentions", () => {
  it("reads trailing @ and # queries", () => {
    expect(activeMentionQuery("请 @mi")).toEqual({ kind: "@", query: "mi" });
    expect(activeMentionQuery("看 #登")).toEqual({ kind: "#", query: "登" });
    expect(activeMentionQuery("@miku 继续")).toBeNull();
  });

  it("replaces the mention token", () => {
    expect(replaceMentionToken([{ type: "text", value: "请 @mi" }], "@Miku ")).toEqual([
      { type: "text", value: "请 @Miku " },
    ]);
  });

  it("lists compact and fork commands", () => {
    expect(filterCommands("comp").map((item) => item.label)).toEqual(["compact"]);
  });

  it("returns every matching person for an @ query", () => {
    const names = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
    expect(filterMentions("@", "", names.map(agent), []).map((item) => item.label)).toEqual(names);
    expect(filterMentions("@", "甲", names.map(agent), []).map((item) => item.label)).toEqual(["甲"]);
  });
});
