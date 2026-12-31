import { beforeEach, describe, expect, it } from "vitest";
import { applyLanguageSetting, t } from "../../i18n";
import type { Agent, ChatMessage, ChatSession, RunEvent, Squad } from "../../domain/types";
import {
  assignmentReplies,
  chronologicalAssignmentReplies,
  cardLiveAgentId,
  coveredBridgeIds,
  foldedAssignmentReplyIds,
  liveAssignmentAudience,
  openAssignmentAssigneeIds,
  parseAssignmentSubtask,
  taskIdFromBridgeMessage,
  resolveTurnTarget,
  shouldHideAssistantSpeaker,
  speakerForMessage,
  subtaskEmbedForMessage,
} from "./message-speaker";

const agents: Agent[] = [
  {
    id: "lead",
    name: "队长甲",
    avatar: "L",
    description: "",
    instructions: "",
    runtimeId: "cursor",
    model: "",
    maxConcurrentTasks: 1,
    skillIds: [],
    mcpIds: [],
  },
  {
    id: "member",
    name: "队员乙",
    avatar: "M",
    description: "",
    instructions: "",
    runtimeId: "cursor",
    model: "",
    maxConcurrentTasks: 1,
    skillIds: [],
    mcpIds: [],
  },
];

const squads: Squad[] = [
  {
    id: "sq1",
    name: "产品小队",
    description: "",
    instructions: "",
    leaderAgentId: "lead",
    memberAgentIds: ["member"],
  },
];

function message(partial: Partial<ChatMessage> & Pick<ChatMessage, "id" | "role">): ChatMessage {
  return {
    sessionId: "s1",
    content: "",
    runId: null,
    failureReason: null,
    elapsedMs: null,
    messageKind: "message",
    quickActions: [],
    timeline: [],
    attachments: [],
    createdAt: "",
    ...partial,
  };
}

describe("assignmentReplies", () => {
  it("用户点名的候选和口头安排不会生成执行卡片", () => {
    const messages = [
      message({ id: "u1", role: "user", content: "[@测试库查询](mention://agent/member) [@测试日志](mention://agent/log) 查一个账号" }),
      message({ id: "a1", role: "assistant", agentId: "lead", content: "我来安排测试库查询和测试日志。" }),
    ];
    expect(assignmentReplies(messages).size).toBe(0);
    expect(openAssignmentAssigneeIds(messages).size).toBe(0);
    expect(liveAssignmentAudience(messages, "member")).toBeNull();
    expect(liveAssignmentAudience(messages, "log")).toBeNull();
  });

  it("两张派活卡片各自收回自己队员的回复", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "a-db",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
      }),
      message({
        id: "a-log",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "log",
      }),
      message({
        id: "r-log",
        role: "assistant",
        agentId: "log",
        audienceType: "agent",
        audienceId: "lead",
      }),
    ];
    const grouped = assignmentReplies(messages);
    expect(grouped.get("a-db")).toEqual([]);
    expect(grouped.get("a-log")?.map((item) => item.id)).toEqual(["r-log"]);
    expect(foldedAssignmentReplyIds(messages).has("r-log")).toBe(true);
    expect([...openAssignmentAssigneeIds(messages)]).toEqual(["member", "log"]);
  });

  it("负责人的卡片内回复和评论归到这张卡片，给用户的总结留在外面", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "a1",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
      }),
      message({ id: "r1", role: "assistant", agentId: "member", audienceType: "agent", audienceId: "lead" }),
      message({
        id: "note",
        role: "assistant",
        agentId: "lead",
        audienceType: "agent",
        audienceId: "member",
        messageKind: "card_note",
        content: "等他写完即可",
      }),
      message({ id: "r2", role: "assistant", agentId: "member", audienceType: "agent", audienceId: "lead" }),
      message({ id: "summary", role: "assistant", agentId: "lead", audienceType: "user", content: "文档齐全" }),
    ];
    expect(assignmentReplies(messages).get("a1")?.map((item) => item.id)).toEqual(["r1", "note", "r2"]);
    expect(foldedAssignmentReplyIds(messages).has("summary")).toBe(false);

    const interleaved = [...messages.slice(0, -3), messages.at(-1)!, ...messages.slice(-3, -1)];
    expect(chronologicalAssignmentReplies(interleaved).get("a1")?.map((item) => item.id)).toEqual(["r1"]);
  });

  it("负责人再派一张单时另开卡片，不塞进上一张派活", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "a1",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
      }),
      message({
        id: "d1",
        role: "assistant",
        agentId: "lead",
        messageKind: "delegation",
        audienceType: "agent",
        audienceId: "member",
        sourceMeta: { delegationId: "del-1" },
        content: "去测一下",
      }),
    ];
    expect([...assignmentReplies(messages).keys()]).toEqual(["a1", "d1"]);
    expect(assignmentReplies(messages).get("a1")?.map((item) => item.id)).toEqual([]);
    expect(foldedAssignmentReplyIds(messages).has("d1")).toBe(false);
  });

  it("派单后的交回和评论收进同一张卡片", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "d1",
        role: "assistant",
        agentId: "lead",
        messageKind: "delegation",
        audienceType: "agent",
        audienceId: "member",
        sourceMeta: { delegationId: "del-1" },
        content: "去测一下",
      }),
      message({
        id: "n1",
        role: "assistant",
        agentId: "member",
        audienceType: "agent",
        audienceId: "del-1",
        messageKind: "card_note",
        sourceMeta: { delegationId: "del-1" },
        content: "测完了",
      }),
      message({ id: "summary", role: "assistant", agentId: "lead", audienceType: "user", content: "可以合" }),
    ];
    expect(assignmentReplies(messages, "lead").get("d1")?.map((item) => item.id)).toEqual(["n1"]);
    expect(foldedAssignmentReplyIds(messages, "lead").has("n1")).toBe(true);
    expect(foldedAssignmentReplyIds(messages, "lead").has("summary")).toBe(false);
  });

  it("派单交回没有 sourceMeta 时，仍按 audienceId 收进卡片", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "d1",
        role: "assistant",
        agentId: "lead",
        messageKind: "delegation",
        audienceType: "agent",
        audienceId: "member",
        sourceMeta: { delegationId: "del-1" },
        content: "去测一下",
      }),
      message({
        id: "n1",
        role: "assistant",
        agentId: "member",
        audienceType: "agent",
        audienceId: "del-1",
        messageKind: "card_note",
        content: "测完了",
      }),
    ];
    expect(assignmentReplies(messages, "lead").get("d1")?.map((item) => item.id)).toEqual(["n1"]);
  });

  it("负责人直接 @ 队员时开卡片，对方再 @ 别人仍留在这张卡里", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "at-1",
        role: "assistant",
        agentId: "lead",
        audienceType: "agent",
        audienceId: "member",
        content: "先核对长度",
      }),
      message({
        id: "at-2",
        role: "assistant",
        agentId: "member",
        audienceType: "agent",
        audienceId: "reviewer",
        content: "请看一眼提示",
      }),
      message({
        id: "at-3",
        role: "assistant",
        agentId: "reviewer",
        audienceType: "agent",
        audienceId: "member",
        content: "提示可以",
      }),
    ];
    expect(assignmentReplies(messages, "lead").get("at-1")?.map((item) => item.id)).toEqual(["at-2", "at-3"]);
  });

  it("队员只评论时仍收回这张卡片，不另开一条给用户的回复", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "a1",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
      }),
      message({
        id: "note",
        role: "assistant",
        agentId: "member",
        audienceType: "agent",
        audienceId: "lead",
        messageKind: "card_note",
        content: "还在对仓库",
      }),
    ];
    expect(assignmentReplies(messages).get("a1")?.map((item) => item.id)).toEqual(["note"]);
    expect(foldedAssignmentReplyIds(messages).has("note")).toBe(true);
  });

  it("同一张卡片收下同一队员的多条回复", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "a1",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
      }),
      message({ id: "r1", role: "assistant", agentId: "member", audienceType: "agent", audienceId: "lead", runId: "run-1" }),
      message({ id: "r2", role: "assistant", agentId: "member", audienceType: "agent", audienceId: "lead", runId: "run-1" }),
    ];
    expect(assignmentReplies(messages).get("a1")?.map((item) => item.id)).toEqual(["r1", "r2"]);
  });

  it("同一队员被连续派活两次时，回复只归到最近的卡片", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "a-first",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
      }),
      message({ id: "r-first", role: "assistant", agentId: "member", audienceType: "agent", audienceId: "lead" }),
      message({ id: "a-note", role: "assistant", agentId: "lead", audienceType: "user" }),
      message({
        id: "a-second",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
      }),
      message({ id: "r-second", role: "assistant", agentId: "member", audienceType: "agent", audienceId: "lead" }),
      message({ id: "a-summary", role: "assistant", agentId: "lead", audienceType: "user" }),
    ];
    const grouped = assignmentReplies(messages);
    expect(grouped.get("a-first")?.map((item) => item.id)).toEqual(["r-first"]);
    expect(grouped.get("a-second")?.map((item) => item.id)).toEqual(["r-second"]);
  });

  it("同一人连续两张卡片时，回复按内容回到各自的卡片", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "a-finance",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
        content: "给 `fsw-vue-finance-apps` 提 MR，分支 `feat/7201726397-ca-force-upgrade`",
      }),
      message({
        id: "a-npm",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
        content: "给组件库 `fsw-npm-ui` 提 MR，分支 `feat/7165152969-esop-ca-open`",
      }),
      message({
        id: "run:npm",
        role: "assistant",
        agentId: "member",
        audienceType: "agent",
        audienceId: "lead",
        runId: "npm-run",
        content: "搜索代码 fsw-npm-ui",
      }),
      message({
        id: "run:finance",
        role: "assistant",
        agentId: "member",
        audienceType: "agent",
        audienceId: "lead",
        runId: "finance-run",
        content: "feat/7201726397-ca-force-upgrade 已提交",
      }),
    ];
    const grouped = assignmentReplies(messages);
    expect(grouped.get("a-finance")?.map((item) => item.id)).toEqual(["run:finance"]);
    expect(grouped.get("a-npm")?.map((item) => item.id)).toEqual(["run:npm"]);
  });

  it("被派的人再 @ 别人时留在原来的卡片，负责人再 @ 才新开", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "a-cmdb",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
        content: "发到 SIT",
      }),
      message({
        id: "done",
        role: "assistant",
        agentId: "member",
        audienceType: "agent",
        audienceId: "lead",
        content: "发布成功",
      }),
      message({
        id: "back",
        role: "assistant",
        agentId: "member",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "lead",
        content: "pages SIT 已发完",
      }),
      message({
        id: "ask",
        role: "assistant",
        agentId: "lead",
        audienceType: "agent",
        audienceId: "member",
        content: "先确认分支",
      }),
      message({
        id: "summary",
        role: "assistant",
        agentId: "lead",
        audienceType: "user",
        content: "已发完",
      }),
      message({
        id: "a-next",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "log",
        content: "再查前端",
      }),
    ];
    const grouped = assignmentReplies(messages, "lead");
    expect([...grouped.keys()]).toEqual(["a-cmdb", "a-next"]);
    expect(grouped.get("a-cmdb")?.map((item) => item.id)).toEqual(["done", "back", "ask"]);
    expect(foldedAssignmentReplyIds(messages, "lead").has("back")).toBe(true);
    expect(foldedAssignmentReplyIds(messages, "lead").has("summary")).toBe(false);
    expect(grouped.get("a-next")).toEqual([]);
  });
});

describe("liveAssignmentAudience", () => {
  it("队员还在跑时，用同一轮的派活消息认出负责人", () => {
    const messages = [
      message({ id: "u1", role: "user" }),
      message({
        id: "assign",
        role: "assistant",
        agentId: "lead",
        messageKind: "assignment",
        audienceType: "agent",
        audienceId: "member",
      }),
    ];
    expect(liveAssignmentAudience(messages, "member")).toBe("lead");
    expect(liveAssignmentAudience(messages, "lead")).toBeNull();
  });
});

describe("resolveTurnTarget / speaker role", () => {
  beforeEach(() => {
    applyLanguageSetting("zh-CN");
  });
  it("单独对智能体时不显示队长队员，即使该智能体在别的小队里", () => {
    const user = message({
      id: "u1",
      role: "user",
      targetType: "agent",
      targetId: "lead",
      turnId: "t1",
    });
    const assistant = message({
      id: "a1",
      role: "assistant",
      agentId: "lead",
      turnId: "t1",
    });
    const speaker = speakerForMessage(assistant, agents, squads, null, {
      messages: [user, assistant],
    });
    expect(speaker?.roleLabel).toBe(t("chat.role.agent"));
    expect(speaker?.roleKind).toBe("solo");
  });

  it("同一对话里后一轮改成小队时显示队长队员", () => {
    const soloUser = message({
      id: "u1",
      role: "user",
      targetType: "agent",
      targetId: "lead",
      turnId: "t1",
    });
    const soloAssistant = message({
      id: "a1",
      role: "assistant",
      agentId: "lead",
      turnId: "t1",
    });
    const squadUser = message({
      id: "u2",
      role: "user",
      targetType: "squad",
      targetId: "sq1",
      turnId: "t2",
    });
    const leadReply = message({
      id: "a2",
      role: "assistant",
      agentId: "lead",
      turnId: "t2",
    });
    const memberReply = message({
      id: "a3",
      role: "assistant",
      agentId: "member",
      turnId: "t2",
      audienceType: "agent",
      audienceId: "lead",
    });
    const messages = [soloUser, soloAssistant, squadUser, leadReply, memberReply];
    expect(speakerForMessage(soloAssistant, agents, squads, null, { messages })?.roleLabel).toBe(t("chat.role.agent"));
    expect(speakerForMessage(leadReply, agents, squads, null, { messages })?.roleLabel).toBe(t("chat.role.lead"));
    expect(speakerForMessage(memberReply, agents, squads, null, { messages })?.roleLabel).toBe(t("chat.role.member"));
    expect(speakerForMessage(memberReply, agents, squads, null, { messages })?.audienceRole).toBe(t("chat.role.lead"));
  });

  it("助手消息没有 target 时，从同 turn 用户消息解析", () => {
    const user = message({
      id: "u1",
      role: "user",
      targetType: "squad",
      targetId: "sq1",
      turnId: "t1",
    });
    const assistant = message({
      id: "a1",
      role: "assistant",
      agentId: "lead",
      turnId: "t1",
    });
    expect(resolveTurnTarget(assistant, [user, assistant])).toEqual({ type: "squad", id: "sq1" });
  });

  it("直播气泡可回退到当前会话目标", () => {
    const session: ChatSession = {
      id: "s1",
      projectId: null,
      title: "聊",
      targetType: "squad",
      targetId: "sq1",
      createdAt: "",
      updatedAt: "",
    };
    const live = message({ id: "live", role: "assistant", agentId: "member" });
    expect(resolveTurnTarget(live, [], session)).toEqual({ type: "squad", id: "sq1" });
  });
});

describe("assignment / speaker collapse", () => {
  it("keeps a self-assigned task as a card and hides the later bridge text", () => {
    const assignment = message({
      id: "assign:task-1",
      role: "assistant",
      agentId: "lead",
      messageKind: "assignment",
      audienceType: "agent",
      audienceId: "lead",
      content: "请处理子任务「修复支付机构 CA」（`66309320-4eb5-4e22-903f-badc0dd84686`），完成后向我汇报。",
    });
    const bridge = message({
      id: "bridge:66309320-4eb5-4e22-903f-badc0dd84686",
      role: "assistant",
      agentId: "lead",
      audienceType: "agent",
      audienceId: "lead",
      content: "PC 和中台这两处已经改完。",
    });
    expect(taskIdFromBridgeMessage(bridge)).toBe("66309320-4eb5-4e22-903f-badc0dd84686");
    expect(coveredBridgeIds([assignment, bridge]).has(bridge.id)).toBe(true);
    expect(coveredBridgeIds([bridge]).has(bridge.id)).toBe(false);
  });

  it("parses subtask title and id from assignment text", () => {
    expect(parseAssignmentSubtask(
      "请处理子任务「实现：交收审驳回后认证审自动驳回」（`39187a5c-aaaa-bbbb-cccc-ddddeeeeffff`），完成后向我汇报。",
    )).toEqual({
      title: "实现：交收审驳回后认证审自动驳回",
      id: "39187a5c-aaaa-bbbb-cccc-ddddeeeeffff",
    });
  });

  it("hides repeated speaker only for consecutive user-facing replies", () => {
    const first = message({ id: "a1", role: "assistant", agentId: "lead" });
    const second = message({ id: "a2", role: "assistant", agentId: "lead" });
    const assignment = message({
      id: "asg",
      role: "assistant",
      agentId: "lead",
      messageKind: "assignment",
      audienceType: "agent",
      audienceId: "member",
    });
    expect(shouldHideAssistantSpeaker(first, second)).toBe(true);
    expect(shouldHideAssistantSpeaker(assignment, second)).toBe(false);
    expect(shouldHideAssistantSpeaker(undefined, second)).toBe(false);
  });

  it("does not embed a second subtask card under the lead reply", () => {
    const assignment = message({
      id: "asg",
      role: "assistant",
      agentId: "lead",
      messageKind: "assignment",
      audienceType: "agent",
      audienceId: "member",
      content: "请处理子任务「实现：交收审驳回后认证审自动驳回」（`39187a5c-aaaa-bbbb-cccc-ddddeeeeffff`），完成后向我汇报。",
    });
    const first = message({ id: "a1", role: "assistant", agentId: "lead", content: "子任务已建好" });
    expect(subtaskEmbedForMessage([assignment, first], 1)).toBeNull();
  });

  it("工作流总览消息没有 agentId 时用会话负责人的名字和头像", () => {
    const note = message({ id: "w1", role: "assistant", content: "工作流开始运行" });
    const session = {
      id: "wf-run:run-1",
      targetType: "agent",
      targetId: "lead",
    } as ChatSession;
    const speaker = speakerForMessage(note, agents, squads, null, { session });
    expect(speaker?.name).toBe("队长甲");
    expect(speaker?.avatar).toBe("L");
  });

  it("任务评论显示写下它的智能体，没有作者时标成评论", () => {
    const authored = message({ id: "c1", role: "system", agentId: "member", content: "结论" });
    const anonymous = message({ id: "c2", role: "system", content: "结论" });
    expect(speakerForMessage(authored, agents, squads, "lead")?.name).toBe("队员乙");
    expect(speakerForMessage(authored, agents, squads, "lead")?.avatar).toBe("M");
    expect(speakerForMessage(anonymous, agents, squads, "lead")?.name).toBe(t("chat.commentAuthor"));
  });
});

function run(partial: Pick<RunEvent, "runId" | "agentId" | "status">): RunEvent {
  return {
    sessionId: "s1",
    chunk: null,
    error: null,
    timelineItem: null,
    elapsedMs: null,
    ...partial,
  };
}

function assign(id: string, audienceId = "member"): ChatMessage {
  return message({
    id,
    role: "assistant",
    agentId: "lead",
    messageKind: "assignment",
    audienceType: "agent",
    audienceId,
  });
}

describe("cardLiveAgentId", () => {
  const states = { "run-2": run({ runId: "run-2", agentId: "member", status: "running" }) };

  it("直播气泡在这张卡片里时，状态挂在这里", () => {
    const card = assign("a2");
    const live = message({
      id: "run:run-2",
      role: "assistant",
      agentId: "member",
      audienceType: "agent",
      audienceId: "lead",
      runId: "run-2",
      content: "正在发布",
    });
    const messages = [message({ id: "u1", role: "user" }), card, live];
    const replies = assignmentReplies(messages).get("a2") ?? [];
    expect(cardLiveAgentId(card, replies, states, "s1", messages)).toBe("member");
  });

  it("同一次运行留在先开口的卡片，后面新开的空卡片不再挂状态", () => {
    const earlier = assign("a1");
    const settled = message({
      id: "settled",
      role: "assistant",
      agentId: "member",
      audienceType: "agent",
      audienceId: "lead",
      runId: "run-2",
      content: "插图已补上",
    });
    const summary = message({ id: "summary", role: "assistant", agentId: "lead", audienceType: "user", content: "可以再发一次" });
    const later = assign("a2");
    const live = message({
      id: "run:run-2",
      role: "assistant",
      agentId: "member",
      audienceType: "agent",
      audienceId: "lead",
      runId: "run-2",
      content: "正在发布",
    });
    const messages = [message({ id: "u1", role: "user" }), earlier, settled, summary, later, live];
    const grouped = assignmentReplies(messages);
    expect(grouped.get("a1")?.map((item) => item.id)).toEqual(["settled", "run:run-2"]);
    expect(cardLiveAgentId(earlier, grouped.get("a1") ?? [], states, "s1", messages)).toBe("member");
    expect(cardLiveAgentId(later, grouped.get("a2") ?? [], states, "s1", messages)).toBe("");
  });

  it("只写过一句没有 run 的评论时，也不要把后面的运行挂回来", () => {
    const earlier = assign("a1");
    const note = message({
      id: "note",
      role: "assistant",
      agentId: "member",
      audienceType: "agent",
      audienceId: "lead",
      messageKind: "card_note",
      content: "还在对仓库",
    });
    const later = assign("a2");
    const live = message({
      id: "run:run-2",
      role: "assistant",
      agentId: "member",
      runId: "run-2",
    });
    const messages = [message({ id: "u1", role: "user" }), earlier, note, later, live];
    const grouped = assignmentReplies(messages);
    expect(cardLiveAgentId(earlier, grouped.get("a1") ?? [], states, "s1", messages)).toBe("");
    expect(cardLiveAgentId(later, grouped.get("a2") ?? [], states, "s1", messages)).toBe("member");
  });

  it("刚派出去、人还没开口时，状态留在这张卡片", () => {
    const card = assign("a1");
    const messages = [message({ id: "u1", role: "user" }), card];
    expect(cardLiveAgentId(card, [], states, "s1", messages)).toBe("member");
  });

  it("换了一轮之后，上面那张还没回复的卡片不再占着状态", () => {
    const card = assign("a1");
    const messages = [
      message({ id: "u1", role: "user" }),
      card,
      message({ id: "u2", role: "user" }),
    ];
    expect(cardLiveAgentId(card, [], states, "s1", messages)).toBe("");
  });
});
