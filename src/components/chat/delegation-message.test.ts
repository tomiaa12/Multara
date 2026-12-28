// @vitest-environment node
import { describe, expect, it } from "vitest";
import type { ChatMessage } from "../../domain/types";
import type { SessionDelegation } from "../../services/backend";
import {
  delegationForMessage,
  isDelegationCardMessage,
  orphanDelegations,
} from "./delegation-message";

function message(extra: Partial<ChatMessage> = {}): ChatMessage {
  return {
    id: "m1",
    sessionId: "s1",
    role: "assistant",
    content: "去测一下",
    runId: null,
    agentId: "lead",
    audienceType: "agent",
    audienceId: "member",
    failureReason: null,
    elapsedMs: null,
    messageKind: "message",
    quickActions: [],
    timeline: [],
    attachments: [],
    createdAt: "now",
    ...extra,
  };
}

const running: SessionDelegation = {
  id: "d1",
  sessionId: "s1",
  kind: "delegate",
  fromAgentId: "lead",
  toAgentId: "member",
  brief: "去测一下",
  status: "running",
  result: null,
  afterId: null,
  createdAt: "now",
};

describe("delegation card messages", () => {
  it("recognizes a card from messageKind or sourceMeta", () => {
    expect(isDelegationCardMessage(message({ messageKind: "delegation" }))).toBe(true);
    expect(isDelegationCardMessage(message({ sourceMeta: { delegationId: "d1" } }))).toBe(true);
    expect(isDelegationCardMessage(message())).toBe(false);
  });

  it("prefers the live delegation record", () => {
    const card = message({ sourceMeta: { delegationId: "d1" } });
    expect(delegationForMessage(card, [running])).toEqual(running);
  });

  it("falls back to the message when the record is missing", () => {
    const card = message({ messageKind: "delegation", sourceMeta: { delegationId: "d1" } });
    expect(delegationForMessage(card, [])).toMatchObject({
      id: "d1",
      brief: "去测一下",
      fromAgentId: "lead",
      toAgentId: "member",
      status: "done",
    });
  });

  it("keeps delegations that have no timeline message", () => {
    const card = message({ sourceMeta: { delegationId: "d1" } });
    expect(orphanDelegations([card], [running, { ...running, id: "d2" }]).map((item) => item.id)).toEqual(["d2"]);
  });
});
