// @vitest-environment node
import { describe, expect, test } from "vitest";
import type { ChatMessage } from "../../domain/types";
import { mergePersistedMessages, messageIsRunning, messageRunOpen } from "./message-run-state";

function message(partial: Partial<ChatMessage> & Pick<ChatMessage, "id" | "createdAt">): ChatMessage {
  return {
    sessionId: "s",
    role: "assistant",
    content: "",
    runId: null,
    failureReason: null,
    elapsedMs: null,
    messageKind: "message",
    quickActions: [],
    timeline: [],
    attachments: [],
    ...partial,
  };
}

describe("messageIsRunning", () => {
  test("keeps a Cursor live bubble running after segmented text arrives", () => {
    const live = message({
      id: "run:r1",
      createdAt: "t1",
      runId: "r1",
      content: "第一段",
    });
    expect(messageIsRunning(live, "running")).toBe(true);
  });

  test("treats a persisted interim reply as not the spinning card", () => {
    const interim = message({
      id: "uuid",
      createdAt: "t2",
      runId: "r1",
      content: "先核对类型。",
    });
    expect(messageIsRunning(interim, "running")).toBe(false);
    expect(messageRunOpen("running")).toBe(true);
  });

  test("stops both once the run ends", () => {
    const live = message({ id: "run:r1", createdAt: "t1", runId: "r1", content: "结论" });
    expect(messageIsRunning(live, "completed")).toBe(false);
    expect(messageRunOpen("completed")).toBe(false);
  });
});

describe("mergePersistedMessages", () => {
  test("puts the earlier live bubble before a later interim reply", () => {
    const user = message({ id: "user", createdAt: "2026-01-01T00:00:00Z", role: "user" });
    const interim = message({
      id: "interim",
      createdAt: "2026-01-01T00:02:00Z",
      runId: "r1",
      content: "进展",
    });
    const live = message({
      id: "run:r1",
      createdAt: "2026-01-01T00:01:00Z",
      runId: "r1",
      content: "第一段第二段",
    });
    expect(mergePersistedMessages([user, interim], [live]).map((item) => item.id)).toEqual([
      "user",
      "run:r1",
      "interim",
    ]);
  });
});
