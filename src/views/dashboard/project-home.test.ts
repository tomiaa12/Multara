import { describe, expect, it } from "vitest";
import type { BootstrapData, Project, RunEvent } from "../../domain/types";
import { buildHomeProject, matchesHomeFilter, orderHomeProjects, projectSwitchWorkers, recentIdleStatus, type HomeProject } from "./project-home";

function baseData(overrides: Partial<BootstrapData> = {}): BootstrapData {
  return {
    projects: [],
    workspaces: [],
    runtimes: [],
    agents: [
      {
        id: "miku",
        name: "Miku",
        avatar: "🎤",
        description: "",
        instructions: "",
        runtimeId: "rt",
        model: "auto",
        maxConcurrentTasks: 1,
        skillIds: [],
        mcpIds: [],
      },
      {
        id: "reviewer",
        name: "审稿",
        avatar: "👀",
        description: "",
        instructions: "",
        runtimeId: "rt",
        model: "auto",
        maxConcurrentTasks: 1,
        skillIds: [],
        mcpIds: [],
      },
    ],
    squads: [],
    sessions: [],
    tasks: [],
    resources: [],
    stats: {
      completedToday: 0,
      running: 0,
      queued: 0,
      failedToday: 0,
    },
    automations: [],
    inbox: [],
    settings: {},
    ...overrides,
  };
}

const project: Project = {
  id: "p1",
  name: "需求 A",
  note: "",
  workspaceCount: 1,
  createdAt: "2026-01-01T00:00:00Z",
  openedAt: "2026-01-01T00:00:00Z",
};

describe("buildHomeProject workers", () => {
  it("新对话只选了目标时不展示智能体", () => {
    const data = baseData({
      sessions: [
        {
          id: "s1",
          projectId: "p1",
          title: "新对话",
          targetType: "agent",
          targetId: "reviewer",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
      ],
      workspaces: [
        {
          id: "w1",
          projectId: "p1",
          name: "repo",
          kind: "folder",
          sourcePath: "/tmp/repo",
          workPath: "/tmp/repo",
          branch: null,
          isolationMode: "direct",
          createdAt: "2026-01-01T00:00:00Z",
        },
      ],
    });
    expect(buildHomeProject(project, data, {}).workers).toEqual([]);
  });

  it("空闲时展示回复过 / 执行过任务的智能体", () => {
    const data = baseData({
      sessions: [
        {
          id: "s1",
          projectId: "p1",
          title: "聊审稿",
          targetType: "agent",
          targetId: "reviewer",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
        {
          id: "s2",
          projectId: "p1",
          title: "聊 Miku",
          targetType: "agent",
          targetId: "miku",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-01T00:00:00Z",
          lastRunAgentId: "miku",
          lastRunAt: "2026-01-01T12:00:00Z",
        },
      ],
      tasks: [
        {
          id: "t1",
          sessionId: "s1",
          title: "审稿",
          description: "",
          agentId: "reviewer",
          status: "done",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
      ],
      workspaces: [
        {
          id: "w1",
          projectId: "p1",
          name: "repo",
          kind: "folder",
          sourcePath: "/tmp/repo",
          workPath: "/tmp/repo",
          branch: null,
          isolationMode: "direct",
          createdAt: "2026-01-01T00:00:00Z",
        },
      ],
    });
    const finished: Record<string, RunEvent> = {
      r1: {
        runId: "r1",
        sessionId: "s2",
        agentId: "miku",
        status: "completed",
        chunk: null,
        error: null,
        timelineItem: null,
        elapsedMs: 1000,
      },
    };
    const home = buildHomeProject(
      project,
      data,
      finished,
      Date.parse("2026-01-02T03:00:00Z"),
    );
    expect(home.workers.map((item) => item.key)).toEqual([
      "agent:miku",
      "agent:reviewer",
    ]);
    expect(home.workers.find((item) => item.key === "agent:reviewer")?.image).toBe("👀");
    expect(home.activityLabel).toMatch(/15/);
  });

  it("新建空对话不顶掉上次处理的人与相对时间", () => {
    const data = baseData({
      sessions: [
        {
          id: "s-new",
          projectId: "p1",
          title: "新对话",
          targetType: "agent",
          targetId: "reviewer",
          createdAt: "2026-01-02T04:00:00Z",
          updatedAt: "2026-01-02T04:00:00Z",
        },
        {
          id: "s-miku",
          projectId: "p1",
          title: "聊 Miku",
          targetType: "agent",
          targetId: "miku",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-01T12:00:00Z",
          lastRunAgentId: "miku",
          lastRunAt: "2026-01-01T12:00:00Z",
        },
      ],
      workspaces: [
        {
          id: "w1",
          projectId: "p1",
          name: "repo",
          kind: "folder",
          sourcePath: "/tmp/repo",
          workPath: "/tmp/repo",
          branch: null,
          isolationMode: "direct",
          createdAt: "2026-01-01T00:00:00Z",
        },
      ],
    });
    const home = buildHomeProject(
      project,
      data,
      {},
      Date.parse("2026-01-02T04:00:00Z"),
    );
    expect(home.workers.map((item) => item.key)).toEqual(["agent:miku"]);
    expect(home.activityLabel).toMatch(/16/);
  });

  it("有进行中时只展示进行中的智能体", () => {
    const data = baseData({
      sessions: [
        {
          id: "s1",
          projectId: "p1",
          title: "聊审稿",
          targetType: "agent",
          targetId: "reviewer",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
        {
          id: "s2",
          projectId: "p1",
          title: "聊 Miku",
          targetType: "agent",
          targetId: "miku",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-01T00:00:00Z",
        },
      ],
      workspaces: [
        {
          id: "w1",
          projectId: "p1",
          name: "repo",
          kind: "folder",
          sourcePath: "/tmp/repo",
          workPath: "/tmp/repo",
          branch: null,
          isolationMode: "direct",
          createdAt: "2026-01-01T00:00:00Z",
        },
      ],
    });
    const runs: Record<string, RunEvent> = {
      r1: {
        runId: "r1",
        sessionId: "s2",
        agentId: "miku",
        status: "running",
        chunk: null,
        error: null,
        timelineItem: null,
        elapsedMs: null,
      },
    };
    const home = buildHomeProject(project, data, runs);
    expect(home.workers.map((item) => item.key)).toEqual(["agent:miku"]);
    expect(home.filters).toContain("running");
    expect(home.activityLabel).toBe("");
  });

  it("需求对话 @ 另一个需求时，对方不出现工作中头像；任务关联的需求会", () => {
    const other: Project = { ...project, id: "p2", name: "需求 B" };
    const running = {
      r1: {
        runId: "r1",
        sessionId: "chat",
        agentId: "miku",
        status: "running" as const,
        chunk: null,
        error: null,
        timelineItem: null,
        elapsedMs: null,
      },
      r2: {
        runId: "r2",
        sessionId: "task-session",
        agentId: "reviewer",
        status: "running" as const,
        chunk: null,
        error: null,
        timelineItem: null,
        elapsedMs: null,
      },
    };
    const data = baseData({
      sessions: [
        {
          id: "chat",
          projectId: "p1",
          projectIds: ["p1", "p2"],
          title: "需求里的对话",
          targetType: "agent",
          targetId: "miku",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
        {
          id: "task-session",
          projectId: "p2",
          projectIds: ["p2"],
          title: "任务",
          targetType: "agent",
          targetId: "reviewer",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
      ],
      tasks: [
        {
          id: "t1",
          sessionId: "task-session",
          title: "任务",
          description: "",
          agentId: "reviewer",
          status: "in_progress",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
      ],
    });
    const mentioned = buildHomeProject(other, data, running);
    expect(mentioned.workers.map((item) => item.key)).toEqual(["agent:reviewer"]);
    expect(mentioned.filters).toContain("running");
    const own = buildHomeProject(project, data, running);
    expect(own.workers.map((item) => item.key)).toEqual(["agent:miku"]);
  });

  it("运行时全局名额满了时，别的会话里等待的智能体算排队中", () => {
    const data = baseData({
      runtimes: [{
        id: "rt",
        name: "Cursor",
        provider: "cursor",
        command: "cursor-agent",
        args: [],
        path: null,
        version: null,
        status: "online",
        maxConcurrent: 1,
      }],
      sessions: [
        {
          id: "s1",
          projectId: "p1",
          title: "审稿",
          targetType: "agent",
          targetId: "reviewer",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
        {
          id: "s2",
          projectId: "p1",
          title: "Miku",
          targetType: "agent",
          targetId: "miku",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-01T00:00:00Z",
        },
      ],
      workspaces: [
        {
          id: "w1",
          projectId: "p1",
          name: "repo",
          kind: "folder",
          sourcePath: "/tmp/repo",
          workPath: "/tmp/repo",
          branch: null,
          isolationMode: "direct",
          createdAt: "2026-01-01T00:00:00Z",
        },
      ],
    });
    const runs: Record<string, RunEvent> = {
      running: {
        runId: "running",
        sessionId: "s1",
        agentId: "reviewer",
        status: "running",
        chunk: null,
        error: null,
        timelineItem: null,
        elapsedMs: null,
      },
      waiting: {
        runId: "waiting",
        sessionId: "s2",
        agentId: "miku",
        status: "queued",
        chunk: null,
        error: null,
        timelineItem: null,
        elapsedMs: null,
      },
    };
    const home = buildHomeProject(project, data, runs);
    expect(home.workerSentence).toMatch(/排队中|queued/);
    expect(home.workerSentence).toContain("Miku");
    expect(home.workers.map((item) => item.key).sort()).toEqual(["agent:miku", "agent:reviewer"]);
  });

  it("把这个需求的收件箱未读加总", () => {
    const inboxItem = (patch: Partial<BootstrapData["inbox"][number]>) => ({
      id: "inbox",
      sessionId: "s1",
      projectId: null,
      taskId: null,
      title: "",
      preview: "",
      status: "completed",
      read: false,
      readMessageId: null,
      unreadCount: 1,
      createdAt: "2026-01-01T00:00:00Z",
      ...patch,
    });
    const data = baseData({
      sessions: [
        {
          id: "s1",
          projectId: "p1",
          title: "对话",
          targetType: "agent",
          targetId: "miku",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
      ],
      inbox: [
        inboxItem({ id: "on-session", unreadCount: 2 }),
        inboxItem({ id: "same-session", projectId: "p1", unreadCount: 1 }),
        inboxItem({ id: "by-project", sessionId: "loose", projectId: "p1", unreadCount: 5 }),
        inboxItem({ id: "other", sessionId: "other", projectId: "p2", unreadCount: 9 }),
        inboxItem({ id: "node", sessionId: "wf-node:x", projectId: "p1", unreadCount: 4 }),
        inboxItem({ id: "archived", projectId: "p1", unreadCount: 7, archivedAt: "2026-01-03T00:00:00Z" }),
      ],
    });
    expect(buildHomeProject(project, data, {}).unreadCount).toBe(8);
  });

  it("子任务和派回主对话的任务不计入需求未读", () => {
    const data = baseData({
      sessions: [
        {
          id: "s1",
          projectId: "p1",
          title: "对话",
          targetType: "agent",
          targetId: "miku",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
        },
      ],
      tasks: [
        {
          id: "child",
          sessionId: "child-session",
          title: "子任务",
          description: "",
          agentId: "miku",
          status: "done",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
          parentTaskId: "parent",
        },
        {
          id: "delegated",
          sessionId: "delegated-session",
          title: "派出去的",
          description: "",
          agentId: "miku",
          status: "done",
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-02T00:00:00Z",
          originSessionId: "s1",
        },
      ],
      inbox: [
        {
          id: "main",
          sessionId: "s1",
          projectId: "p1",
          taskId: null,
          title: "",
          preview: "",
          status: "completed",
          read: false,
          readMessageId: null,
          unreadCount: 1,
          createdAt: "2026-01-01T00:00:00Z",
        },
        {
          id: "child",
          sessionId: "child-session",
          projectId: "p1",
          taskId: "child",
          title: "",
          preview: "",
          status: "completed",
          read: false,
          readMessageId: null,
          unreadCount: 4,
          createdAt: "2026-01-01T00:00:00Z",
        },
        {
          id: "delegated",
          sessionId: "delegated-session",
          projectId: "p1",
          taskId: "delegated",
          title: "",
          preview: "",
          status: "completed",
          read: false,
          readMessageId: null,
          unreadCount: 3,
          createdAt: "2026-01-01T00:00:00Z",
        },
      ],
    });
    expect(buildHomeProject(project, data, {}).unreadCount).toBe(1);
  });
});

describe("orderHomeProjects", () => {
  const rows = [
    { id: "early", archivedAt: "2026-01-01T00:00:00Z" },
    { id: "missing", archivedAt: null },
    { id: "late", archivedAt: "2026-03-01T00:00:00Z" },
  ];

  it("已归档按归档时间倒序，没有时间的排在后面", () => {
    expect(orderHomeProjects(rows, "archived").map((row) => row.id)).toEqual(["late", "early", "missing"]);
  });

  it("其他筛选保持原顺序", () => {
    expect(orderHomeProjects(rows, "all")).toBe(rows);
  });
});

function homeRow(patch: Partial<HomeProject>): HomeProject {
  return {
    id: "p",
    name: "",
    note: "",
    workspaces: [],
    pill: "ready",
    pillText: "",
    archived: false,
    archivedAt: null,
    statusId: null,
    filters: [],
    meta: "",
    workingMeta: "",
    workerSentence: "",
    workerParts: [],
    idleLine: "",
    activityLabel: "",
    idleEndedAt: null,
    workers: [],
    sessionIds: [],
    unreadCount: 0,
    gitCount: 0,
    folderCount: 0,
    searchText: "",
    ...patch,
  };
}

describe("projectSwitchWorkers", () => {
  const miku = {
    key: "agent:miku",
    name: "Miku",
    kind: "agent" as const,
    initial: "M",
    image: "",
    title: "Miku",
  };
  const shown = { key: "agent:miku", name: "Miku", image: "", title: "Miku" };

  it("进行中显示当前的人", () => {
    const row = homeRow({
      filters: ["running"],
      activityLabel: "2 小时前",
      workers: [miku],
    });
    expect(projectSwitchWorkers(row)).toEqual({
      workers: [shown],
      idleLabel: "",
    });
  });

  it("一小时内完成的显示最近的头像和时间", () => {
    const now = Date.parse("2026-01-02T03:00:00Z");
    const row = homeRow({
      idleEndedAt: "2026-01-02T02:20:00Z",
      activityLabel: "40 分钟前",
      workers: [miku, { ...miku, key: "agent:old", name: "Old" }],
    });
    expect(projectSwitchWorkers(row, now)).toEqual({
      workers: [shown],
      idleLabel: "40 分钟前",
    });
  });

  it("超过一小时不显示头像和状态", () => {
    const now = Date.parse("2026-01-02T03:00:00Z");
    const row = homeRow({
      idleEndedAt: "2026-01-02T01:00:00Z",
      activityLabel: "2 小时前",
      workers: [miku],
    });
    expect(projectSwitchWorkers(row, now)).toEqual({
      workers: [],
      idleLabel: "",
    });
  });
});

describe("recentIdleStatus", () => {
  const worker = { key: "agent:miku", name: "Miku", image: "" };

  it("一小时内保留头像和相对时间", () => {
    const now = Date.parse("2026-01-02T03:00:00Z");
    const endedAt = "2026-01-02T02:20:00Z";
    expect(recentIdleStatus(endedAt, worker, now).workers).toEqual([worker]);
    expect(recentIdleStatus(endedAt, worker, now).idleLabel).not.toBe("");
  });

  it("超过一小时或没有执行者时不展示", () => {
    const now = Date.parse("2026-01-02T03:00:00Z");
    expect(recentIdleStatus("2026-01-02T01:00:00Z", worker, now)).toEqual({
      workers: [],
      idleLabel: "",
    });
    expect(recentIdleStatus("2026-01-02T02:20:00Z", null, now)).toEqual({
      workers: [],
      idleLabel: "",
    });
  });
});

describe("matchesHomeFilter", () => {
  it("自定义阶段只留下指定了该状态、且未归档的需求", () => {
    const developing = homeRow({ statusId: "developing" });
    const other = homeRow({ statusId: "testing" });
    const archived = homeRow({ statusId: "developing", archived: true });
    expect(matchesHomeFilter(developing, "developing", "")).toBe(true);
    expect(matchesHomeFilter(other, "developing", "")).toBe(false);
    expect(matchesHomeFilter(archived, "developing", "")).toBe(false);
    expect(matchesHomeFilter(archived, "archived", "")).toBe(true);
  });
});
