import type {
  Agent,
  Automation,
  BootstrapData,
  ChatMessage,
  FileContent,
  FileEntry,
  GitRepositoryStatus,
  InboxItem,
  Project,
  Squad,
  Task,
  Workspace,
} from "../domain/types";

const MINUTE_MS = 60_000;

function ago(minutes: number) {
  return new Date(Date.now() - minutes * MINUTE_MS).toISOString();
}

function fileLanguage(path: string) {
  if (path.endsWith(".vue")) return "html";
  if (path.endsWith(".ts")) return "typescript";
  if (path.endsWith(".rs")) return "rust";
  if (path.endsWith(".json")) return "json";
  if (path.endsWith(".md")) return "markdown";
  return "plaintext";
}

function file(path: string, name = path.split("/").pop() ?? path): FileEntry {
  return { name, path, isDirectory: false, depth: 0 };
}

function dir(path: string, name = path.split("/").pop() ?? path): FileEntry {
  return { name, path, isDirectory: true, depth: 0 };
}

const WEB_TREE: Record<string, FileEntry[]> = {
  "": [
    dir("src"),
    dir("public"),
    file("package.json"),
    file("index.html"),
    file("vite.config.ts"),
  ],
  src: [
    dir("src/views", "views"),
    dir("src/stores", "stores"),
    dir("src/components", "components"),
    file("src/App.vue", "App.vue"),
    file("src/router.ts", "router.ts"),
    file("src/main.ts", "main.ts"),
  ],
  "src/views": [
    file("src/views/LoginView.vue", "LoginView.vue"),
    file("src/views/SettingsView.vue", "SettingsView.vue"),
    file("src/views/InboxView.vue", "InboxView.vue"),
  ],
  "src/stores": [
    file("src/stores/session.ts", "session.ts"),
    file("src/stores/app.ts", "app.ts"),
  ],
  "src/components": [
    file("src/components/ChatPanel.vue", "ChatPanel.vue"),
    file("src/components/TaskCard.vue", "TaskCard.vue"),
  ],
  public: [
    file("public/favicon.svg", "favicon.svg"),
  ],
};

const API_TREE: Record<string, FileEntry[]> = {
  "": [
    dir("src"),
    file("Cargo.toml"),
    file("README.md"),
  ],
  src: [
    dir("src/auth", "auth"),
    dir("src/routes", "routes"),
    file("src/main.rs", "main.rs"),
  ],
  "src/auth": [
    file("src/auth/session.rs", "session.rs"),
    file("src/auth/redirect.rs", "redirect.rs"),
  ],
  "src/routes": [
    file("src/routes/login.rs", "login.rs"),
  ],
};

const FILES: Record<string, string> = {
  "package.json": `{
  "name": "northwind",
  "private": true,
  "scripts": {
    "dev": "vite",
    "test": "vitest run"
  }
}
`,
  "README.md": `# Northwind

店铺后台。登录改造在 \`feat/login\`，过期后回到原来的页面，而不是首页。
`,
  ".gitignore": "node_modules\ndist\n.DS_Store\n",
  "src/App.vue": `<script setup lang="ts">
import { RouterView } from "vue-router";
</script>

<template>
  <RouterView />
</template>
`,
  "src/main.ts": `import { createApp } from "vue";
import App from "./App.vue";

createApp(App).mount("#app");
`,
  "src/router.ts": `import { createRouter, createWebHistory } from "vue-router";

export const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: "/login", component: () => import("./views/LoginView.vue") },
    { path: "/inbox", component: () => import("./views/InboxView.vue") },
    { path: "/settings", component: () => import("./views/SettingsView.vue") },
  ],
});
`,
  "src/views/LoginView.vue": `<script setup lang="ts">
import { ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { restoreSession } from "../stores/session";

const route = useRoute();
const router = useRouter();
const account = ref("");
const password = ref("");
const error = ref("");

async function submit() {
  error.value = "";
  const ok = await restoreSession(account.value, password.value);
  if (!ok) {
    error.value = "账号或密码不对";
    return;
  }
  const next = typeof route.query.redirect === "string" ? route.query.redirect : "/inbox";
  await router.replace(next);
}
</script>

<template>
  <form @submit.prevent="submit">
    <input v-model="account" autocomplete="username" />
    <input v-model="password" type="password" autocomplete="current-password" />
    <p v-if="error">{{ error }}</p>
    <button type="submit">登录</button>
  </form>
</template>
`,
  "src/stores/session.ts": `const REDIRECT_KEY = "northwind.redirect";

export function rememberRedirect(path: string) {
  sessionStorage.setItem(REDIRECT_KEY, path);
}

export async function restoreSession(account: string, password: string) {
  if (!account || password.length < 8) return false;
  return true;
}
`,
  "src/views/SettingsView.vue": `<script setup lang="ts">
import { ref } from "vue";

const theme = ref<"dark" | "light" | "system">("system");
</script>
`,
  "src/views/InboxView.vue": `<template>
  <section>未读会话会留在这里，直到你打开它。</section>
</template>
`,
  "src/components/ChatPanel.vue": `<script setup lang="ts">
defineProps<{ sessionId: string }>();
</script>
`,
  "src/components/TaskCard.vue": `<script setup lang="ts">
defineProps<{ title: string; owner: string }>();
</script>
`,
  "src/stores/app.ts": `export const appName = "Northwind";
`,
  "index.html": `<!doctype html>
<html lang="zh-CN">
  <head><title>Northwind</title></head>
  <body><div id="app"></div></body>
</html>
`,
  "vite.config.ts": `import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

export default defineConfig({ plugins: [vue()] });
`,
  "public/favicon.svg": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"></svg>
`,
  "Cargo.toml": `[package]
name = "northwind-api"
edition = "2021"
`,
  "src/main.rs": `mod auth;
mod routes;

fn main() {
    routes::login::serve();
}
`,
  "src/auth/session.rs": `pub struct Session {
    pub account: String,
    pub next: Option<String>,
}
`,
  "src/auth/redirect.rs": `pub fn safe_next(value: &str) -> Option<&str> {
    if value.starts_with("/") && !value.starts_with("//") {
        return Some(value);
    }
    None
}
`,
  "src/routes/login.rs": `use crate::auth::{redirect::safe_next, session::Session};

pub fn serve() {
    let next = safe_next("/inbox");
    let _session = Session { account: String::new(), next: next.map(str::to_string) };
}
`,
};

function message(
  id: string,
  sessionId: string,
  role: "user" | "assistant",
  content: string,
  minutes: number,
  agentId: string | null,
): ChatMessage {
  return {
    id,
    sessionId,
    role,
    content,
    runId: role === "assistant" ? `run-${id}` : null,
    agentId,
    audienceType: role === "assistant" ? "user" : null,
    failureReason: null,
    elapsedMs: role === "assistant" ? 42_000 : null,
    messageKind: "message",
    quickActions: [],
    timeline: [],
    attachments: [],
    createdAt: ago(minutes),
  };
}

function talk(
  id: string,
  role: "user" | "assistant",
  content: string,
  minutes: number,
  agentId: string | null,
  audienceId: string | null,
): ChatMessage {
  return {
    ...message(id, "welcome", role, content, minutes, agentId),
    targetType: "squad",
    targetId: "preview-squad",
    audienceType: audienceId ? "agent" : role === "user" ? null : "user",
    audienceId,
    runId: role === "assistant" ? `run-${id}` : null,
  };
}

const LOGIN_THREAD: ChatMessage[] = [
  talk("login-user", "user", "登录过期要回到原来的页面。前端改跳转，后端校验 next，不要把外链放进来。", 46, null, null),
  talk("login-miku", "assistant", "林澄，LoginView 先读 redirect。没有记录就去收件箱。后端只接受站内路径，字段就叫 next。", 40, "miku", "lin"),
  talk("login-lin", "assistant", "页面改好了。next 不是 / 开头，或者是 // 开头的，我都丢掉。", 34, "lin", "miku"),
  talk("login-miku-2", "assistant", "可以。Nova 的接口已经按 next 返回，你不用再改参数名。", 28, "miku", "lin"),
];

function thread(sessionId: string, user: string, assistant: string, agentId: string, minutes: number): ChatMessage[] {
  return [
    message(`${sessionId}-u`, sessionId, "user", user, minutes + 12, null),
    message(`${sessionId}-a`, sessionId, "assistant", assistant, minutes, agentId),
  ];
}

const THREADS: Record<string, ChatMessage[]> = {
  welcome: LOGIN_THREAD,
  "s-login": LOGIN_THREAD.map((item) => ({
    ...item,
    id: `login-${item.id}`,
    sessionId: "s-login",
  })),
  "s-export": thread(
    "s-export",
    "把这次任务的工具调用和改过的文件导出成 Markdown，方便贴到评审里。",
    "导出包含提问、结论和改动文件表。文件名用任务标题，代码块保持原来的语言标记。",
    "lin",
    80,
  ),
  "s-theme": thread(
    "s-theme",
    "设置里的主题要能跟随系统，并且深色时编辑器一起变。",
    "设置项增加「跟随系统」。切换时同步 `data-theme`，Monaco 用同一套深色主题。",
    "nova",
    140,
  ),
  "s-review": thread(
    "s-review",
    "提交前想在 Git 面板里看行内 diff，不要只看文件名。",
    "未暂存和已暂存分成两组。点文件打开 Monaco diff，不覆盖编辑器里还没保存的内容。",
    "qiu",
    200,
  ),
  "s-board": thread(
    "s-board",
    "看板卡片要能在列之间拖动，松手后状态跟着变。",
    "拖到「进行中」会把任务标成 in_progress，并记到这列的顺序里。刷新后顺序还在。",
    "an",
    260,
  ),
  "s-badge": thread(
    "s-badge",
    "收件箱未读不要只靠红点，把条数标出来。",
    "未读数来自还没看过的助手消息。打开会话后清零，侧栏角标一起更新。",
    "yue",
    320,
  ),
  "s-release": thread(
    "s-release",
    "发版前让小队先跑检查，再写更新说明。",
    "队长先看测试和 diff，成员再补发布说明。两步都留在同一个任务里。",
    "miku",
    20,
  ),
};

export function showcaseMessages(sessionId: string): ChatMessage[] {
  return THREADS[sessionId] ?? [];
}

export function showcaseDirectory(workspaceId: string, path?: string): FileEntry[] {
  const tree = workspaceId === "ws-api" ? API_TREE : WEB_TREE;
  return tree[path || ""] ?? [];
}

export function showcaseFile(workspaceId: string, path: string): FileContent | null {
  const content = FILES[path];
  if (content == null) return null;
  const language = fileLanguage(path);
  return {
    workspaceId,
    path,
    content,
    language,
    size: content.length,
    readOnly: false,
  };
}

export function showcaseDeviceHosts() {
  return [{ alias: "studio", target: "lin@192.168.1.20", label: "Studio" }];
}

export function showcaseHostDevices() {
  return {
    devices: [
      {
        id: "ios:iphone-17",
        name: "iPhone 17",
        platform: "ios" as const,
        kind: "simulator" as const,
        state: "booted" as const,
        detail: "iOS 26.3",
      },
      {
        id: "ios:iphone-16",
        name: "iPhone 16",
        platform: "ios" as const,
        kind: "simulator" as const,
        state: "off" as const,
        detail: "iOS 18.5",
      },
      {
        id: "ssh:studio/ios:iphone-16-pro",
        name: "iPhone 16 Pro",
        platform: "ios" as const,
        kind: "simulator" as const,
        state: "off" as const,
        detail: "iOS 18.5",
        host: "studio",
      },
      {
        id: "avd:Pixel_8",
        name: "Pixel 8",
        platform: "android" as const,
        kind: "emulator" as const,
        state: "off" as const,
        detail: "API 35",
      },
      {
        id: "adb:pixel-7",
        name: "Pixel 7",
        platform: "android" as const,
        kind: "phone" as const,
        state: "booted" as const,
        detail: "Android 15",
      },
    ],
    notes: [] as string[],
  };
}

export function showcaseGit(projectId: string): GitRepositoryStatus[] {
  if (projectId !== "req-login") return [];
  return [
    {
      workspaceId: "ws-login",
      name: "前端",
      path: "~/work/前端/.worktrees/login",
      branch: "feat/login",
      upstream: "origin/feat/login",
      ahead: 1,
      behind: 0,
      hasRemote: true,
      merging: false,
      commitMessage: "",
      changes: [
        { path: "src/views/LoginView.vue", indexStatus: "M", worktreeStatus: " ", staged: true },
        { path: "src/stores/session.ts", indexStatus: " ", worktreeStatus: "M", staged: false },
      ],
      branches: ["feat/login", "main"],
      remoteBranches: ["origin/feat/login", "origin/main"],
    },
    {
      workspaceId: "ws-api",
      name: "后端",
      path: "~/work/后端/.worktrees/login",
      branch: "feat/login",
      upstream: "origin/feat/login",
      ahead: 1,
      behind: 0,
      hasRemote: true,
      merging: false,
      commitMessage: "",
      changes: [
        { path: "src/auth/redirect.rs", indexStatus: " ", worktreeStatus: "M", staged: false },
        { path: "src/routes/login.rs", indexStatus: "A", worktreeStatus: " ", staged: true },
      ],
      branches: ["feat/login", "main"],
      remoteBranches: ["origin/feat/login", "origin/main"],
    },
  ];
}

function project(id: string, name: string, note: string, minutes: number): Project {
  return {
    id,
    name,
    note,
    workspaceCount: 1,
    createdAt: ago(minutes + 400),
    openedAt: ago(minutes),
  };
}

function workspace(
  id: string,
  projectId: string,
  branch: string | null,
  isolationMode: Workspace["isolationMode"],
  minutes: number,
  name = "northwind",
): Workspace {
  return {
    id,
    projectId,
    name,
    kind: branch ? "git" : "folder",
    sourcePath: `~/work/${name}`,
    workPath: branch ? `~/work/${name}/.worktrees/${branch.replace("feat/", "")}` : `~/work/${name}`,
    branch,
    isolationMode,
    createdAt: ago(minutes),
  };
}

function runtime(
  id: string,
  name: string,
  command: string,
  version: string | null,
  status: "online" | "not_found",
): BootstrapData["runtimes"][number] {
  return {
    id,
    name,
    provider: id,
    command,
    args: [],
    path: status === "online" ? `~/.local/bin/${command}` : null,
    version,
    status,
    maxConcurrent: id === "cursor" ? 6 : 3,
  };
}

function agent(
  id: string,
  name: string,
  avatar: string,
  runtimeId: string,
  description: string,
  skillIds: string[],
): Agent {
  return {
    id,
    name,
    avatar,
    description,
    instructions: description,
    runtimeId,
    model: "auto",
    maxConcurrentTasks: 3,
    skillIds,
    mcpIds: id === "miku" ? ["browser"] : [],
    systemKey: id === "miku" ? "miku" : null,
    systemInstructions: id === "miku" ? "你是 Miku，Multara 的默认总管（Miku）。" : null,
  };
}

export function createShowcase(): BootstrapData {
  const projects = [
    { ...project("req-login", "登录改造", "过期后回到原来的页面", 30), workspaceCount: 2 },
    project("req-theme", "深色主题", "设置页跟随系统，编辑器一起变", 90),
    project("req-chat", "聊天导出", "把一次任务整理成 Markdown", 150),
    project("req-git", "Git 审查", "提交前先看行内 diff", 210),
    project("req-inbox", "收件箱角标", "未读要显示条数", 280),
    project("req-release", "周五发版", "小队先检查，再写更新说明", 40),
  ];
  const workspaces = [
    workspace("ws-login", "req-login", "feat/login", "worktree", 30, "前端"),
    workspace("ws-api", "req-login", "feat/login", "worktree", 28, "后端"),
    workspace("ws-theme", "req-theme", "feat/theme", "worktree", 90),
    workspace("ws-chat", "req-chat", "main", "direct", 150),
    workspace("ws-git", "req-git", null, "copy", 210),
    workspace("ws-inbox", "req-inbox", "feat/inbox-badge", "worktree", 280),
    workspace("ws-release", "req-release", "release/1.15", "worktree", 40),
  ];
  const agents = [
    agent("miku", "Miku", "/miku-avatar.jpg", "cursor", "总管。拆任务，决定谁先动手。", ["security-review"]),
    agent("lin", "林澄", "/avatars/lin.svg", "claude", "负责界面和交互，对照现有组件改。", ["figma-to-code"]),
    agent("nova", "Nova", "/avatars/nova.svg", "codex", "写数据和接口，补失败时的退路。", ["security-review"]),
    agent("qiu", "邱野", "/avatars/qiu.svg", "opencode", "看 diff，提交前把不该进仓库的改动挑出来。", ["browser-test"]),
    agent("an", "安然", "/avatars/an.svg", "qwen", "看板、筛选和长列表的交互。", ["browser-test"]),
    agent("yue", "月", "/avatars/yue.svg", "kimi", "收件箱、通知和还没看完的会话。", []),
    agent("reviewer", "审查员", "/avatars/reviewer.svg", "gemini", "对照说明验收，不直接改业务代码。", ["security-review"]),
  ];
  const squads: Squad[] = [
    {
      id: "preview-squad",
      name: "产品开发小队",
      description: "界面、接口和审查分给三个人。队长先定范围。",
      instructions: "先确认范围，再分给对应的人。",
      leaderAgentId: "miku",
      memberAgentIds: ["miku", "lin", "nova"],
    },
    {
      id: "release-squad",
      name: "发布小队",
      description: "发版前跑检查，并整理更新说明。",
      instructions: "先看测试和 diff，再写用户能看懂的更新说明。",
      leaderAgentId: "reviewer",
      memberAgentIds: ["reviewer", "qiu", "yue"],
    },
  ];
  const sessions: BootstrapData["sessions"] = [
    { id: "welcome", projectId: "req-login", projectIds: ["req-login"], title: "登录过期后回到原来的页面", targetType: "squad", targetId: "preview-squad", createdAt: ago(50), updatedAt: ago(36), defaultMode: "agent" },
    { id: "s-login", projectId: "req-login", projectIds: ["req-login"], title: "登录过期后回到原来的页面", targetType: "agent", targetId: "miku", createdAt: ago(50), updatedAt: ago(36), defaultMode: "agent" },
    { id: "s-export", projectId: "req-chat", projectIds: ["req-chat"], title: "把任务导出成 Markdown", targetType: "agent", targetId: "lin", createdAt: ago(100), updatedAt: ago(80) },
    { id: "s-theme", projectId: "req-theme", projectIds: ["req-theme"], title: "主题跟随系统", targetType: "agent", targetId: "nova", createdAt: ago(160), updatedAt: ago(140) },
    { id: "s-review", projectId: "req-git", projectIds: ["req-git"], title: "Git 面板里看行内 diff", targetType: "squad", targetId: "preview-squad", createdAt: ago(220), updatedAt: ago(200) },
    { id: "s-board", projectId: "req-inbox", projectIds: ["req-inbox"], title: "看板卡片跨列拖动", targetType: "agent", targetId: "an", createdAt: ago(280), updatedAt: ago(260) },
    { id: "s-badge", projectId: "req-inbox", projectIds: ["req-inbox"], title: "收件箱显示未读条数", targetType: "agent", targetId: "yue", createdAt: ago(340), updatedAt: ago(320) },
    { id: "s-release", projectId: "req-release", projectIds: ["req-release"], title: "周五发版检查", targetType: "squad", targetId: "release-squad", createdAt: ago(40), updatedAt: ago(20) },
    { id: "s-webhook", projectId: "req-release", projectIds: ["req-release"], title: "合并后通知飞书", targetType: "agent", targetId: "yue", createdAt: ago(400), updatedAt: ago(380) },
  ];
  const tasks: Task[] = [
    { id: "task-1", sessionId: "s-login", title: "登录过期后回到原来的页面", description: "记住过期前的路径，登录成功后回去。", agentId: "miku", status: "in_progress", createdAt: ago(50), updatedAt: ago(36), changedFileCount: 2, changedFiles: [{ workspaceId: "ws-login", filePath: "src/views/LoginView.vue" }, { workspaceId: "ws-login", filePath: "src/stores/session.ts" }], review: "pending" },
    { id: "task-2", sessionId: "s-export", title: "把任务导出成 Markdown", description: "工具调用和改过的文件放进同一份说明。", agentId: "lin", status: "todo", createdAt: ago(100), updatedAt: ago(80) },
    { id: "task-3", sessionId: "s-theme", title: "主题跟随系统", description: "浅色、深色、跟随系统，编辑器一起变。", agentId: "nova", status: "in_progress", createdAt: ago(160), updatedAt: ago(140), changedFileCount: 1, changedFiles: [{ workspaceId: "ws-theme", filePath: "src/views/SettingsView.vue" }] },
    { id: "task-4", sessionId: "s-review", title: "Git 面板里看行内 diff", description: "暂存和未暂存分开，点开是 diff。", agentId: "qiu", status: "todo", createdAt: ago(220), updatedAt: ago(200) },
    { id: "task-5", sessionId: "s-board", title: "看板卡片跨列拖动", description: "松手后状态和列顺序一起更新。", agentId: "an", status: "backlog", createdAt: ago(280), updatedAt: ago(260) },
    { id: "task-6", sessionId: "s-badge", title: "收件箱显示未读条数", description: "打开会话后角标清零。", agentId: "yue", status: "done", createdAt: ago(340), updatedAt: ago(300), resultKind: "success", review: "seen" },
    { id: "task-7", sessionId: "s-release", title: "周五发版检查", description: "小队先看测试和 diff，再写更新说明。", agentId: "reviewer", status: "in_progress", createdAt: ago(40), updatedAt: ago(18) },
    { id: "task-8", sessionId: "s-webhook", title: "合并后通知飞书", description: "主分支合并成功时给群里一条摘要。", agentId: "yue", status: "blocked", createdAt: ago(400), updatedAt: ago(370) },
    { id: "task-9", sessionId: "s-export", title: "导出时带上失败原因", description: "失败的运行不要只写「已结束」。", agentId: "lin", status: "backlog", createdAt: ago(110), updatedAt: ago(100) },
    { id: "task-10", sessionId: "s-theme", title: "窗口缩放后记住布局", description: "侧栏宽度和打开的文件下次还在。", agentId: "nova", status: "done", createdAt: ago(500), updatedAt: ago(420), resultKind: "success", review: "seen" },
    { id: "task-11", sessionId: "s-review", title: "不要覆盖未保存的编辑", description: "智能体改过的文件，编辑器里还有草稿时留下草稿。", agentId: "qiu", status: "todo", createdAt: ago(230), updatedAt: ago(210) },
    { id: "task-12", sessionId: "s-board", title: "按小队筛选看板", description: "只看某个小队正在做的卡片。", agentId: "an", status: "cancelled", createdAt: ago(600), updatedAt: ago(580), resultKind: "stopped" },
  ];
  const inbox: InboxItem[] = [
    { id: "in-1", sessionId: "welcome", projectId: "req-login", taskId: "task-1", title: "登录过期后回到原来的页面", preview: "已改 LoginView.vue，密码太短仍停在登录页。", status: "needs_input", read: false, readMessageId: null, unreadCount: 1, createdAt: ago(30) },
    { id: "in-2", sessionId: "s-theme", projectId: "req-theme", taskId: "task-3", title: "主题跟随系统", preview: "深色已经接到编辑器，等你看一眼对比。", status: "completed", read: false, readMessageId: null, unreadCount: 2, createdAt: ago(70) },
    { id: "in-3", sessionId: "s-export", projectId: "req-chat", taskId: "task-2", title: "把任务导出成 Markdown", preview: "导出草稿放在任务目录，还没写失败原因。", status: "completed", read: true, readMessageId: null, unreadCount: 0, createdAt: ago(120) },
    { id: "in-4", sessionId: "s-badge", projectId: "req-inbox", taskId: "task-6", title: "收件箱显示未读条数", preview: "角标会在打开会话后清零。", status: "completed", read: true, readMessageId: null, unreadCount: 0, createdAt: ago(300) },
    { id: "in-5", sessionId: "s-release", projectId: "req-release", taskId: "task-7", title: "周五发版检查", preview: "测试过了，更新说明还差三条。", status: "needs_input", read: false, readMessageId: null, unreadCount: 1, createdAt: ago(15), channelType: "feishu" },
    { id: "in-6", sessionId: "s-webhook", projectId: "req-release", taskId: "task-8", title: "合并后通知飞书", preview: "机器人还没有发消息权限。", status: "failed", read: false, readMessageId: null, unreadCount: 1, createdAt: ago(360), channelType: "feishu" },
  ];
  const automations: Automation[] = [
    { id: "auto-digest", name: "工作日早上的进度摘要", projectId: null, targetType: "agent", targetId: "miku", prompt: "总结昨天完成和还堵着的任务。", inputsTemplate: "", triggerType: "schedule", intervalMinutes: null, eventName: null, enabled: true, lastRunAt: ago(180), createdAt: ago(2000), triggerId: "trig-digest", cronExpression: "0 9 * * 1-5", timezone: "Asia/Shanghai", nextRunAt: ago(-600), webhookToken: null, lastRunStatus: "completed" },
    { id: "auto-release", name: "主分支合并后通知", projectId: "req-release", targetType: "squad", targetId: "release-squad", prompt: "根据合并说明写一条群通知。", inputsTemplate: "", triggerType: "webhook", intervalMinutes: null, eventName: "push", enabled: true, lastRunAt: ago(90), createdAt: ago(900), triggerId: null, cronExpression: null, timezone: "Asia/Shanghai", nextRunAt: null, webhookToken: "wh_northwind", lastRunStatus: "completed" },
    { id: "auto-review", name: "每晚看一眼未暂存的改动", projectId: "req-git", targetType: "agent", targetId: "qiu", prompt: "列出还没提交、也不该进仓库的文件。", inputsTemplate: "", triggerType: "schedule", intervalMinutes: null, eventName: null, enabled: false, lastRunAt: null, createdAt: ago(700), triggerId: "trig-review", cronExpression: "30 22 * * *", timezone: "Asia/Shanghai", nextRunAt: null, webhookToken: null, lastRunStatus: null },
  ];
  return {
    projects,
    workspaces,
    runtimes: [
      runtime("cursor", "Cursor", "cursor-agent", "2026.11.2", "online"),
      runtime("claude", "Claude Code", "claude", "2.0.14", "online"),
      runtime("codex", "Codex", "codex", "0.46.0", "online"),
      runtime("opencode", "OpenCode", "opencode", "0.12.8", "online"),
      runtime("qwen", "Qwen Code", "qwen", "1.4.2", "online"),
      runtime("kimi", "Kimi CLI", "kimi", "0.9.1", "online"),
      runtime("gemini", "Gemini CLI", "gemini", "0.18.0", "online"),
      runtime("copilot", "GitHub Copilot", "copilot", null, "not_found"),
    ],
    agents,
    squads,
    sessions,
    tasks,
    resources: [
      { id: "figma-to-code", kind: "skill", owner: "cursor", scope: "global", sourceLabel: "Cursor", name: "figma-to-code", description: "对照设计稿和现有组件还原界面。", sourcePath: "~/.cursor/skills/figma-to-code", enabled: true, updatedAt: ago(800), transport: "", summary: "", needsAuth: false, configStatus: "" },
      { id: "browser-test", kind: "skill", owner: "cursor", scope: "global", sourceLabel: "Cursor", name: "browser-test", description: "在已登录的浏览器里走一遍改过的页面。", sourcePath: "~/.cursor/skills/browser-test", enabled: true, updatedAt: ago(600), transport: "", summary: "", needsAuth: false, configStatus: "" },
      { id: "security-review", kind: "skill", owner: "multara", scope: "global", sourceLabel: "Multara", name: "security-review", description: "看认证、跳转和密钥有没有写进仓库。", sourcePath: "~/.multara/skills/security-review", enabled: true, updatedAt: ago(400), transport: "", summary: "", needsAuth: false, configStatus: "" },
      { id: "commit-note", kind: "skill", owner: "claude", scope: "global", sourceLabel: "Claude Code", name: "commit-note", description: "按改动写提交说明，不带无关文件。", sourcePath: "~/.claude/skills/commit-note", enabled: true, updatedAt: ago(240), transport: "", summary: "", needsAuth: false, configStatus: "" },
      { id: "figma", kind: "mcp", owner: "cursor", scope: "global", sourceLabel: "Cursor", name: "figma", description: "https://mcp.figma.com/mcp", sourcePath: "~/.cursor/mcp.json", enabled: true, updatedAt: ago(900), transport: "http", summary: "https://mcp.figma.com/mcp", needsAuth: true, configStatus: "needs_auth" },
      { id: "browser", kind: "mcp", owner: "cursor", scope: "global", sourceLabel: "Cursor", name: "browser", description: "npx @playwright/mcp", sourcePath: "~/.cursor/mcp.json", enabled: true, updatedAt: ago(500), transport: "stdio", summary: "npx @playwright/mcp", needsAuth: false, configStatus: "ready" },
      { id: "project-files", kind: "mcp", owner: "multara", scope: "global", sourceLabel: "Multara", name: "project-files", description: "npx @modelcontextprotocol/server-filesystem", sourcePath: "~/.multara/mcp.json", enabled: true, updatedAt: ago(300), transport: "stdio", summary: "npx @modelcontextprotocol/server-filesystem", needsAuth: false, configStatus: "ready" },
      { id: "github", kind: "mcp", owner: "codex", scope: "global", sourceLabel: "Codex", name: "github", description: "https://api.githubcopilot.com/mcp/", sourcePath: "~/.codex/mcp.json", enabled: true, updatedAt: ago(120), transport: "http", summary: "https://api.githubcopilot.com/mcp/", needsAuth: true, configStatus: "ready" },
    ],
    stats: { running: 2, queued: 1, completedToday: 6, failedToday: 1 },
    automations,
    inbox,
    settings: {
      language: "zh-CN",
      theme: "dark",
      fileIconTheme: "material-icon-theme",
      gitExecutable: "git",
      isolationRoot: "~/.multara",
      autoUpdate: "true",
      runTimeoutMinutes: "0",
      webhookPort: "43127",
      stickyScroll: "true",
      wordWrap: "false",
      autoSaveOnFocusLoss: "false",
      branchPrefix: "feat",
      branchPrompt: "",
      commitPrompt: "",
      branchGenMode: "agent",
      branchAgentId: "",
      commitGenMode: "agent",
      commitAgentId: "",
      genApiUrl: "",
      genApiModel: "",
      genApiKey: "",
    },
  };
}
