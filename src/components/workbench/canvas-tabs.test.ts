// @vitest-environment node
import { describe, expect, test } from "vitest";
import type { CanvasInstance, ChatSession } from "../../domain/types";
import { keepUnloadedCanvasTab, requirementSessionIds, visibleCanvasInstances } from "./canvas-tabs";

function session(id: string, projectId: string | null, projectIds?: string[]): ChatSession {
  return {
    id,
    projectId,
    projectIds,
    title: id,
    targetType: "agent",
    targetId: "a",
    createdAt: "",
    updatedAt: "",
  };
}

function canvas(sessionId: string, instanceId: string, visible: boolean): CanvasInstance {
  return {
    instanceId,
    sessionId,
    canvasId: instanceId,
    title: instanceId,
    status: "",
    input: null,
    hasContext: false,
    createdByAgent: null,
    visible,
    createdAt: "",
    updatedAt: "",
  };
}

describe("requirement canvas tabs", () => {
  test("collects sessions of this requirement, including ones linked only in projectIds", () => {
    const ids = requirementSessionIds(
      [
        session("a", "p1"),
        session("b", "p2", ["p1"]),
        session("c", "p2"),
        session("wf-node:run", "p1"),
      ],
      "p1",
    );
    expect(ids).toEqual(["a", "b"]);
  });

  test("keeps visible canvases from every loaded session when the active conversation changes", () => {
    const lists: Record<string, CanvasInstance[]> = {
      a: [canvas("a", "board", true)],
      b: [canvas("b", "notes", true), canvas("a", "board", true)],
    };
    const wanted = visibleCanvasInstances(["a", "b"], () => true, (id) => lists[id] ?? []);
    expect(wanted.map((item) => `${item.sessionId}/${item.instanceId}`)).toEqual(["a/board", "b/notes"]);
  });

  test("drops a canvas once its session list says it is hidden", () => {
    const lists: Record<string, CanvasInstance[]> = { a: [canvas("a", "board", false)] };
    expect(visibleCanvasInstances(["a"], () => true, (id) => lists[id] ?? [])).toEqual([]);
  });

  test("does not treat an unloaded session as having no canvases", () => {
    expect(keepUnloadedCanvasTab("a", ["a", "b"], (id) => id === "b")).toBe(true);
    expect(keepUnloadedCanvasTab("b", ["a", "b"], (id) => id === "b")).toBe(false);
    expect(keepUnloadedCanvasTab("z", ["a", "b"], () => false)).toBe(false);
  });
});
