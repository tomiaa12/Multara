import type { Agent, BootstrapData, ChatMessage, ChatSession, Squad, Task, TimelineItem } from "../domain/types";
import type { AssignmentSubtaskRef } from "../components/chat/message-speaker";
import type { SessionDelegation } from "../services/backend";
import type { useAppStore } from "../stores/app";

export const ANSWER_STYLE_SESSION_ID = "preview-answer-styles";
export const ANSWER_STYLE_LEAD_ID = "preview-answer-miku";
export const ANSWER_STYLE_CODER_ID = "preview-answer-coder";
export const ANSWER_STYLE_REVIEWER_ID = "preview-answer-reviewer";
export const ANSWER_STYLE_SQUAD_ID = "preview-answer-squad";

const at = "2026-12-28T02:10:00.000Z";
const later = "2026-12-28T02:12:40.000Z";
const CHILD_ID = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
const CHILD_TITLE = "核对登录验证码长度";
const PENDING_CHILD_ID = "b2c3d4e5-f6a7-8901-bcde-f12345678901";
const PENDING_CHILD_TITLE = "补过期验证码回归";
const SELF_CHILD_ID = "c3d4e5f6-a7b8-9012-cdef-123456789012";
const SELF_CHILD_TITLE = "队长自己改提交字段";
const PARALLEL_CODER_ID = "d4e5f6a7-b8c9-0123-def0-234567890123";
const PARALLEL_CODER_TITLE = "改登录页长度校验";
const PARALLEL_REVIEW_ID = "e5f6a7b8-c9d0-1234-ef01-345678901234";
const PARALLEL_REVIEW_TITLE = "补过期验证码回归";

let seq = 0;
function event(partial: Partial<TimelineItem> & Pick<TimelineItem, "eventType">): TimelineItem {
  seq += 1;
  return {
    seq,
    callId: null,
    tool: null,
    content: null,
    input: null,
    output: null,
    createdAt: at,
    ...partial,
  };
}

function pair(
  tool: string,
  callId: string,
  input: Record<string, unknown>,
  output: string,
  parentCallId?: string,
): TimelineItem[] {
  return [
    event({ eventType: "tool_use", tool, callId, input, parentCallId }),
    event({ eventType: "tool_result", tool, callId, output, parentCallId }),
  ];
}

function agent(partial: Pick<Agent, "id" | "name" | "avatar">): Agent {
  return {
    description: "",
    instructions: "",
    runtimeId: "cursor",
    model: "auto",
    maxConcurrentTasks: 3,
    skillIds: [],
    mcpIds: [],
    ...partial,
  };
}

function task(partial: Pick<Task, "id" | "title" | "status" | "agentId">): Task {
  return {
    sessionId: `${partial.id}-session`,
    description: "",
    createdAt: at,
    updatedAt: later,
    labels: [],
    originSessionId: ANSWER_STYLE_SESSION_ID,
    originAgentId: ANSWER_STYLE_LEAD_ID,
    ...partial,
  };
}

function message(
  partial: Partial<ChatMessage> & Pick<ChatMessage, "id" | "role" | "content">,
): ChatMessage {
  return {
    sessionId: ANSWER_STYLE_SESSION_ID,
    runId: null,
    failureReason: null,
    elapsedMs: null,
    messageKind: "message",
    quickActions: [],
    timeline: [],
    attachments: [],
    createdAt: at,
    agentId: null,
    audienceType: null,
    audienceId: null,
    ...partial,
  };
}

export const answerStyleAgents: Agent[] = [
  agent({ id: ANSWER_STYLE_LEAD_ID, name: "Miku", avatar: "/miku-avatar.jpg" }),
  agent({ id: ANSWER_STYLE_CODER_ID, name: "Coder", avatar: "C" }),
  agent({ id: ANSWER_STYLE_REVIEWER_ID, name: "Reviewer", avatar: "R" }),
];

export const answerStyleSquad: Squad = {
  id: ANSWER_STYLE_SQUAD_ID,
  name: "登录小队",
  description: "",
  instructions: "",
  leaderAgentId: ANSWER_STYLE_LEAD_ID,
  memberAgentIds: [ANSWER_STYLE_CODER_ID, ANSWER_STYLE_REVIEWER_ID],
};

export const answerStyleSession: ChatSession = {
  id: ANSWER_STYLE_SESSION_ID,
  projectId: null,
  title: "回答样式预览",
  targetType: "squad",
  targetId: ANSWER_STYLE_SQUAD_ID,
  createdAt: at,
  updatedAt: later,
};

export const answerStyleTasks: Task[] = [
  task({ id: CHILD_ID, title: CHILD_TITLE, status: "done", agentId: ANSWER_STYLE_CODER_ID }),
  task({ id: PENDING_CHILD_ID, title: PENDING_CHILD_TITLE, status: "in_progress", agentId: ANSWER_STYLE_REVIEWER_ID }),
  task({ id: SELF_CHILD_ID, title: SELF_CHILD_TITLE, status: "in_progress", agentId: ANSWER_STYLE_LEAD_ID }),
  task({ id: PARALLEL_CODER_ID, title: PARALLEL_CODER_TITLE, status: "done", agentId: ANSWER_STYLE_CODER_ID }),
  task({ id: PARALLEL_REVIEW_ID, title: PARALLEL_REVIEW_TITLE, status: "in_progress", agentId: ANSWER_STYLE_REVIEWER_ID }),
];

export const answerStyleDelegations: SessionDelegation[] = [
  {
    id: "preview-answer-del-running",
    sessionId: ANSWER_STYLE_SESSION_ID,
    kind: "delegate",
    fromAgentId: ANSWER_STYLE_LEAD_ID,
    toAgentId: ANSWER_STYLE_CODER_ID,
    brief: "核对验证码输入长度和提交字段，完成后把结论写回来。",
    status: "running",
    result: null,
    afterId: null,
    createdAt: at,
  },
  {
    id: "preview-answer-del-done",
    sessionId: ANSWER_STYLE_SESSION_ID,
    kind: "delegate",
    fromAgentId: ANSWER_STYLE_LEAD_ID,
    toAgentId: ANSWER_STYLE_REVIEWER_ID,
    brief: "补过期和位数两条回归。",
    status: "done",
    result: "两条回归都绿了，断言已经换成新文案。",
    afterId: null,
    createdAt: later,
  },
  {
    id: "preview-answer-del-discuss",
    sessionId: ANSWER_STYLE_SESSION_ID,
    kind: "discussion",
    fromAgentId: ANSWER_STYLE_LEAD_ID,
    toAgentId: null,
    brief: "验证码失败时，前端提示和后端错误码怎么对齐。",
    status: "running",
    result: null,
    afterId: null,
    createdAt: later,
    participants: [ANSWER_STYLE_CODER_ID, ANSWER_STYLE_REVIEWER_ID],
    nextAgentId: ANSWER_STYLE_REVIEWER_ID,
    transcript: "Coder：前端现在只判断长度，错误码被吞了。\nReviewer：后端 400 要区分过期和位数。",
  },
];

export type AnswerStyleSection = {
  id: string;
  title: string;
  when: string;
  messages: ChatMessage[];
  questionState?: "pending" | "answered" | "skipped" | null;
  runningIds?: string[];
  embedPreviewById?: Record<string, NonNullable<AssignmentSubtaskRef["preview"]>>;
};

export const answerStyleSections: AnswerStyleSection[] = [
  {
    id: "user-reply",
    title: "普通对用户的回答",
    when: "负责人自己做完，或汇总后对用户说话。过程里调过工具时，结束后收成「工作了 N」。",
    messages: [
      message({
        id: "preview-answer-user-1",
        role: "user",
        targetType: "squad",
        targetId: ANSWER_STYLE_SQUAD_ID,
        content: "登录验证码对不上，先看前端校验。",
      }),
      message({
        id: "preview-answer-lead-1",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        content: "前端只拦了空值，长度和过期都没提示。我先把这两处补上。",
        runId: "preview-answer-run-1",
        elapsedMs: 8600,
        timeline: [
          event({ eventType: "thinking", content: "先看登录表单，再核对提交字段。" }),
          ...pair("Read", "ans-r1", { path: "src/views/LoginView.vue", offset: 20, limit: 36 }, "ok"),
          ...pair("Grep", "ans-g1", { pattern: "captcha|verifyCode" }, "LoginView.vue:28"),
          event({
            eventType: "tool_use",
            tool: "Edit",
            callId: "ans-e1",
            input: {
              path: "src/views/LoginView.vue",
              old_string: "if (!code) return;",
              new_string: "if (!code || code.length !== 6) return;",
            },
          }),
          event({ eventType: "tool_result", tool: "Edit", callId: "ans-e1", output: "updated" }),
          ...pair("Shell", "ans-completed-shell", { command: "pnpm test -- login" }, "2 tests passed"),
        ],
      }),
    ],
  },
  {
    id: "internal",
    title: "智能体互相对话",
    when: "负责人 @ 队员后收进一张对话卡片。卡内头像和名字跟回答同一行，过程默认折叠。",
    messages: [
      message({
        id: "preview-answer-user-internal",
        role: "user",
        targetType: "squad",
        targetId: ANSWER_STYLE_SQUAD_ID,
        content: "Coder 查完把结论回给队长。",
      }),
      message({
        id: "preview-answer-lead-at",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_CODER_ID,
        content: "先核对输入长度和提交字段，查完告诉我。",
      }),
      message({
        id: "preview-answer-coder-at",
        role: "assistant",
        agentId: ANSWER_STYLE_CODER_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_LEAD_ID,
        content: "长度校验已经补上，提交字段也对过了。",
        elapsedMs: 5400,
        timeline: [
          event({ eventType: "thinking", content: "先对登录页的长度判断。" }),
          ...pair("Read", "ans-internal-r1", { path: "src/views/LoginView.vue" }, "ok"),
        ],
      }),
    ],
  },
  {
    id: "assignment",
    title: "子任务派活",
    when: "负责人建子任务并指派后，父会话写出对话卡片：头像、名字、@被派人。这一路的回复都留在同一张卡里。",
    messages: [
      message({
        id: "preview-answer-user-asg",
        role: "user",
        targetType: "squad",
        targetId: ANSWER_STYLE_SQUAD_ID,
        content: "把验证码问题拆给 Coder。",
      }),
      message({
        id: "preview-answer-asg",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_CODER_ID,
        messageKind: "assignment",
        content: `请处理子任务「${CHILD_TITLE}」（\`${CHILD_ID}\`），完成后向我汇报。`,
      }),
      message({
        id: "preview-answer-asg-reply",
        role: "assistant",
        agentId: ANSWER_STYLE_CODER_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_LEAD_ID,
        content: "验证码长度已经改成 6 位，错误提示也补上了。",
        elapsedMs: 9100,
      }),
      message({
        id: "preview-answer-asg-summary",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        content: "Coder 已经改完长度校验，可以再试一次登录。",
        elapsedMs: 2100,
      }),
    ],
  },
  {
    id: "assignment-pending",
    title: "子任务等待回复",
    when: "已经派活、负责人先对用户说了一句，被派人还没回。等待状态留在上面那张对话卡片里。",
    messages: [
      message({
        id: "preview-answer-user-pend",
        role: "user",
        targetType: "squad",
        targetId: ANSWER_STYLE_SQUAD_ID,
        content: "回归也一起补上。",
      }),
      message({
        id: "preview-answer-asg-pend",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_REVIEWER_ID,
        messageKind: "assignment",
        content: `请处理子任务「${PENDING_CHILD_TITLE}」（\`${PENDING_CHILD_ID}\`），完成后向我汇报。`,
      }),
      message({
        id: "preview-answer-pend-lead",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        content: "已建子任务，等 Reviewer 回传结果。",
        elapsedMs: 1800,
      }),
    ],
  },
  {
    id: "assignment-parallel",
    title: "同时派给多人",
    when: "负责人同一轮把活派给两个队员，各开一张对话卡片，互不嵌套。",
    messages: [
      message({
        id: "preview-answer-user-parallel",
        role: "user",
        targetType: "squad",
        targetId: ANSWER_STYLE_SQUAD_ID,
        content: "长度校验和回归分开做。",
      }),
      message({
        id: "preview-answer-asg-parallel-coder",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_CODER_ID,
        messageKind: "assignment",
        content: `请处理子任务「${PARALLEL_CODER_TITLE}」（\`${PARALLEL_CODER_ID}\`），完成后向我汇报。`,
      }),
      message({
        id: "preview-answer-asg-parallel-reviewer",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_REVIEWER_ID,
        messageKind: "assignment",
        content: `请处理子任务「${PARALLEL_REVIEW_TITLE}」（\`${PARALLEL_REVIEW_ID}\`），完成后向我汇报。`,
      }),
      message({
        id: "preview-answer-parallel-coder-reply",
        role: "assistant",
        agentId: ANSWER_STYLE_CODER_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_LEAD_ID,
        content: "长度校验已经改完。",
        elapsedMs: 6400,
      }),
      message({
        id: "preview-answer-parallel-reviewer-reply",
        role: "assistant",
        agentId: ANSWER_STYLE_REVIEWER_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_LEAD_ID,
        content: "过期回归还在跑。",
        elapsedMs: 4200,
      }),
    ],
  },
  {
    id: "assignment-self",
    title: "派给自己",
    when: "负责人把子任务派给自己时，只出任务卡，不画 @自己。",
    messages: [
      message({
        id: "preview-answer-user-self",
        role: "user",
        targetType: "squad",
        targetId: ANSWER_STYLE_SQUAD_ID,
        content: "提交字段你自己改。",
      }),
      message({
        id: "preview-answer-asg-self",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_LEAD_ID,
        messageKind: "assignment",
        content: `请处理子任务「${SELF_CHILD_TITLE}」（\`${SELF_CHILD_ID}\`），完成后向我汇报。`,
      }),
    ],
  },
  {
    id: "delegation",
    title: "派单",
    when: "负责人派单后各开一张对话卡片。并发两路就是两张卡，交回结果写在对应卡片里。",
    messages: [
      message({
        id: "preview-answer-user-del",
        role: "user",
        targetType: "squad",
        targetId: ANSWER_STYLE_SQUAD_ID,
        content: "让 Coder 去核对，Reviewer 补回归。",
      }),
      message({
        id: "preview-answer-del-running",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_CODER_ID,
        messageKind: "delegation",
        sourceMeta: { delegationId: "preview-answer-del-running" },
        content: "核对验证码输入长度和提交字段，完成后把结论写回来。",
      }),
      message({
        id: "preview-answer-del-done",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_REVIEWER_ID,
        messageKind: "delegation",
        sourceMeta: { delegationId: "preview-answer-del-done" },
        content: "补过期和位数两条回归。",
      }),
    ],
  },
  {
    id: "discussion",
    title: "讨论派单",
    when: "讨论收进一张对话卡片，发言按顺序往下排，不另套一层。",
    messages: [
      message({
        id: "preview-answer-user-discuss",
        role: "user",
        targetType: "squad",
        targetId: ANSWER_STYLE_SQUAD_ID,
        content: "让他们先对一下错误码。",
      }),
      message({
        id: "preview-answer-del-discuss",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_CODER_ID,
        messageKind: "delegation",
        sourceMeta: { delegationId: "preview-answer-del-discuss" },
        content: "验证码失败时，前端提示和后端错误码怎么对齐。",
      }),
    ],
  },
  {
    id: "card-note",
    title: "卡片内留言",
    when: "派单成员做完，或 session note 留下的话。有内部卡边框，不画 @对方。",
    messages: [
      message({
        id: "preview-answer-user-note",
        role: "user",
        targetType: "squad",
        targetId: ANSWER_STYLE_SQUAD_ID,
        content: "做到一半先留一句。",
      }),
      message({
        id: "preview-answer-note",
        role: "assistant",
        agentId: ANSWER_STYLE_CODER_ID,
        audienceType: "agent",
        audienceId: ANSWER_STYLE_LEAD_ID,
        messageKind: "card_note",
        content: "长度已经对上，提交字段还在看。",
      }),
    ],
  },
  {
    id: "subagent",
    title: "子代理",
    when: "运行时自己拉起的 Task / Agent，出现在过程区。可展开看子过程，结束后有结果。",
    messages: [
      message({
        id: "preview-answer-user-sub",
        role: "user",
        targetType: "agent",
        targetId: ANSWER_STYLE_LEAD_ID,
        content: "让子代理去搜验证码相关代码。",
      }),
      message({
        id: "preview-answer-subagent",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        content: "子代理已经定位到登录表单和校验函数。",
        elapsedMs: 12400,
        timeline: [
          event({
            eventType: "tool_use",
            tool: "Task",
            callId: "ans-task-1",
            input: { description: "搜索验证码校验", prompt: "找出 captcha 校验和错误提示" },
          }),
          event({
            eventType: "thinking",
            callId: null,
            parentCallId: "ans-task-1",
            content: "先在登录页搜 captcha。",
          }),
          ...pair("Grep", "ans-sub-g1", { pattern: "captcha" }, "LoginView.vue:28\nverify.ts:11", "ans-task-1"),
          event({
            eventType: "tool_result",
            tool: "Task",
            callId: "ans-task-1",
            output: "登录页和 verify.ts 里都有长度校验，过期没有单独提示。",
          }),
          event({
            eventType: "agent_end",
            callId: "ans-task-1",
            input: { status: "completed", usage: { toolUses: 1, durationMs: 4200 } },
          }),
        ],
      }),
    ],
  },
  {
    id: "plan",
    title: "计划卡",
    when: "规划模式产出带 markdown 的计划时，挂在这条回答下面。从回答卡片可以直接打开计划审阅。",
    messages: [
      message({
        id: "preview-answer-user-plan",
        role: "user",
        targetType: "agent",
        targetId: ANSWER_STYLE_LEAD_ID,
        content: "先出一版修改计划。",
      }),
      message({
        id: "preview-answer-plan",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        content: "计划如下，确认后我再改。",
        elapsedMs: 4300,
        timeline: [
          event({
            eventType: "plan",
            input: {
              planId: "preview-answer-plan-1",
              revision: 1,
              title: "补验证码校验",
              summary: "先改前端长度和提示，再补两条回归。",
              markdown: "## 步骤\n\n1. 登录页拦住非 6 位验证码\n2. 过期时给出单独提示\n3. 补回归用例",
              steps: [
                { id: "1", text: "登录页拦住非 6 位验证码", status: "pending" },
                { id: "2", text: "过期时给出单独提示", status: "pending" },
                { id: "3", text: "补回归用例", status: "pending" },
              ],
              risks: ["旧客户端仍可能提交 4 位码"],
              questions: [],
              structured: true,
              changedFiles: [],
            },
          }),
        ],
      }),
    ],
  },
  {
    id: "question",
    title: "提问摘要",
    when: "回答末尾抽出问题后，消息上留摘要。真正答题的轮播在输入框上方。",
    questionState: "pending",
    messages: [
      message({
        id: "preview-answer-user-q",
        role: "user",
        targetType: "agent",
        targetId: ANSWER_STYLE_LEAD_ID,
        content: "下一步怎么做？",
      }),
      message({
        id: "preview-answer-question",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        elapsedMs: 2600,
        content: [
          "长度问题已经定位，还差你定一下范围。",
          "",
          "```multara-questions",
          JSON.stringify({
            questions: [
              {
                header: "范围",
                question: "这次先改哪一块？",
                options: [
                  { label: "只改前端提示", description: "先让用户看到长度和过期" },
                  { label: "前后端一起改", description: "错误码和提示一起对齐" },
                ],
              },
            ],
          }),
          "```",
        ].join("\n"),
      }),
    ],
  },
  {
    id: "failure",
    title: "失败",
    when: "先显示失败原因和可用操作，技术详情默认收起。",
    messages: [
      message({
        id: "preview-answer-user-fail",
        role: "user",
        targetType: "agent",
        targetId: ANSWER_STYLE_LEAD_ID,
        content: "继续改。",
      }),
      message({
        id: "preview-answer-fail",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        content: "运行中断，没有生成完整回答。",
        failureReason: "runtime cursor exited with status 1\nError: 登录页文件被占用",
        elapsedMs: 3200,
        timeline: [
          event({ eventType: "thinking", content: "准备改登录页。" }),
          ...pair("Read", "ans-fail-r1", { path: "src/views/LoginView.vue" }, "busy"),
        ],
      }),
    ],
  },
  {
    id: "empty",
    title: "没有正文",
    when: "运行结束但没有可展示文本时，出空回答提示。",
    messages: [
      message({
        id: "preview-answer-user-empty",
        role: "user",
        targetType: "agent",
        targetId: ANSWER_STYLE_LEAD_ID,
        content: "看一下就行。",
      }),
      message({
        id: "preview-answer-empty",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        messageKind: "no_response",
        content: "",
        elapsedMs: 1500,
      }),
    ],
  },
  {
    id: "channel",
    title: "渠道代发",
    when: "智能体替用户往飞书等渠道发消息时，说话人旁写发给谁，下面是代发记录。",
    messages: [
      message({
        id: "preview-answer-user-ch",
        role: "user",
        targetType: "agent",
        targetId: ANSWER_STYLE_LEAD_ID,
        content: "把结论发给产品。",
      }),
      message({
        id: "preview-answer-channel",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        messageKind: "channel_outbound",
        sourceMeta: { recipientLabel: "产品-小林" },
        content: "已把验证码结论发给产品。",
        feishuSends: [
          {
            id: "preview-answer-feishu-1",
            actorRunId: "preview-answer-run-ch",
            label: "产品-小林",
            installationName: "Multara 飞书",
            text: "登录验证码长度已改为 6 位，过期会单独提示。",
            status: "sent",
            revoked: false,
            resendable: false,
          },
        ],
      }),
    ],
  },
  {
    id: "comment",
    title: "任务评论",
    when: "任务评论写成 system 消息。没有智能体时显示「评论」。",
    messages: [
      message({
        id: "preview-answer-comment",
        role: "system",
        content: "验收时请用过期验证码再登一次。",
      }),
    ],
  },
  {
    id: "running",
    title: "运行中",
    when: "正文继续显示，工作过程和终端分别默认收起。",
    runningIds: ["preview-answer-running"],
    messages: [
      message({
        id: "preview-answer-user-run",
        role: "user",
        targetType: "agent",
        targetId: ANSWER_STYLE_LEAD_ID,
        content: "继续核对样式。",
      }),
      message({
        id: "preview-answer-running",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        content: "",
        runId: "preview-answer-run-live",
        timeline: [
          event({ eventType: "thinking", content: "先读登录页，再对提交字段。" }),
          event({ eventType: "text", content: "我会先核对登录表单，再跑相关测试。" }),
          event({
            eventType: "tool_use",
            tool: "Shell",
            callId: "ans-live-shell",
            input: { command: "pnpm test -- login" },
          }),
        ],
      }),
    ],
  },
  {
    id: "genui",
    title: "生成式界面",
    when: "设置里打开生成式界面后，回答中的界面块会嵌在正文里。关闭时仍按代码块显示。",
    messages: [
      message({
        id: "preview-answer-user-ui",
        role: "user",
        targetType: "agent",
        targetId: ANSWER_STYLE_LEAD_ID,
        content: "把核对结果做成表。",
      }),
      message({
        id: "preview-answer-genui",
        role: "assistant",
        agentId: ANSWER_STYLE_LEAD_ID,
        audienceType: "user",
        elapsedMs: 3100,
        content: [
          "核对结果如下：",
          "",
          "```multara-ui",
          JSON.stringify({
            type: "table",
            title: "验证码核对",
            props: {
              columns: [
                { key: "item", label: "项" },
                { key: "result", label: "结果" },
              ],
              rows: [
                { item: "长度", result: "已改为 6 位" },
                { item: "过期提示", result: "待补" },
              ],
            },
          }),
          "```",
        ].join("\n"),
      }),
    ],
  },
];

export const answerStyleSectionOptions = [
  { value: "all", label: "全部样式" },
  ...answerStyleSections.map((item) => ({ value: item.id, label: item.title })),
];

export function answerStyleSection(id: string) {
  return answerStyleSections.find((item) => item.id === id) ?? null;
}

export function allAnswerStyleMessages() {
  return answerStyleSections.flatMap((section) => section.messages);
}

function emptyBootstrap(): BootstrapData {
  return {
    projects: [],
    workspaces: [],
    runtimes: [],
    agents: [],
    squads: [],
    sessions: [],
    tasks: [],
    resources: [],
    stats: { running: 0, queued: 0, completedToday: 0, failedToday: 0 },
    automations: [],
    inbox: [],
    settings: {},
  };
}

function upsertById<T extends { id: string }>(list: T[], items: T[]) {
  const ids = new Set(items.map((item) => item.id));
  return [...list.filter((item) => !ids.has(item.id)), ...items];
}

type AppStore = ReturnType<typeof useAppStore>;

/** 预览页临时写入名字、任务、派单和计划所需数据，离开时撤掉。 */
export function seedAnswerStylePreview(store: AppStore) {
  const createdData = !store.data;
  if (!store.data) store.data = emptyBootstrap();
  store.data.agents = upsertById(store.data.agents, answerStyleAgents);
  store.data.squads = upsertById(store.data.squads, [answerStyleSquad]);
  store.data.tasks = upsertById(store.data.tasks, answerStyleTasks);
  store.data.sessions = upsertById(store.data.sessions, [answerStyleSession]);
  store.messages[ANSWER_STYLE_SESSION_ID] = allAnswerStyleMessages();
  store.delegations[ANSWER_STYLE_SESSION_ID] = answerStyleDelegations;
  return () => {
    if (store.data) {
      const agentIds = new Set(answerStyleAgents.map((item) => item.id));
      const taskIds = new Set(answerStyleTasks.map((item) => item.id));
      store.data.agents = store.data.agents.filter((item) => !agentIds.has(item.id));
      store.data.squads = store.data.squads.filter((item) => item.id !== ANSWER_STYLE_SQUAD_ID);
      store.data.tasks = store.data.tasks.filter((item) => !taskIds.has(item.id));
      store.data.sessions = store.data.sessions.filter((item) => item.id !== ANSWER_STYLE_SESSION_ID);
      if (createdData && !store.data.agents.length && !store.data.sessions.length) {
        store.data = null;
      }
    }
    delete store.messages[ANSWER_STYLE_SESSION_ID];
    delete store.delegations[ANSWER_STYLE_SESSION_ID];
  };
}
