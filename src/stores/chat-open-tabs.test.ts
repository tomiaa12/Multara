// @vitest-environment node
import { describe, expect, it } from "vitest";
import type { ChatMessage, ChatSession } from "../domain/types";
import { findOpenEmptyChatSession, sessionHasSentMessage } from "./chat-open-tabs";

function session(partial: Partial<ChatSession> & Pick<ChatSession, "id">): ChatSession {
  return {
    projectId: null,
    title: "t",
    targetType: "agent",
    targetId: "a",
    createdAt: "",
    updatedAt: "",
    ...partial,
  };
}

describe("sessionHasSentMessage", () => {
  it("treats user messages as sent", () => {
    const messages = [{ role: "user" } as ChatMessage];
    expect(sessionHasSentMessage(session({ id: "1" }), messages)).toBe(true);
  });

  it("uses lastRunAt when messages are not loaded", () => {
    expect(sessionHasSentMessage(session({ id: "1", lastRunAt: "2026-01-01T00:00:00Z" }), undefined)).toBe(true);
    expect(sessionHasSentMessage(session({ id: "1" }), undefined)).toBe(false);
  });
});

describe("findOpenEmptyChatSession", () => {
  it("returns the first open tab without a user message", () => {
    const byId = new Map([
      ["a", session({ id: "a", lastRunAt: "2026-01-01T00:00:00Z" })],
      ["b", session({ id: "b" })],
      ["c", session({ id: "c" })],
    ]);
    const messages: Record<string, ChatMessage[]> = {
      a: [{ role: "user" } as ChatMessage],
      b: [],
    };
    expect(findOpenEmptyChatSession(
      ["a", "b", "c"],
      (id) => byId.get(id),
      (id) => messages[id],
    )).toBe("b");
  });
});