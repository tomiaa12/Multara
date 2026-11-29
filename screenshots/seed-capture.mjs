// 临时自查脚本（screenshots/ 已 gitignore）：注入演示任务 / 收件箱后按页面截图
import { chromium, devices } from "playwright";
import { mkdir } from "node:fs/promises";
import path from "node:path";

const BASE = "http://127.0.0.1:1420";
const OUT = path.resolve(process.env.OUT || "screenshots/responsive/seed");
const VIEWPORTS = [
  { id: "390", width: 390, height: 844, device: "iPhone 15" },
  { id: "820", width: 820, height: 1180, device: "iPad (gen 7)" },
  { id: "1360", width: 1360, height: 860 },
].filter((v) => !process.env.VP || process.env.VP.split(",").includes(v.id));

const PAGES = [
  { id: "projects", hash: "#/projects" },
  { id: "tasks", hash: "#/tasks" },
  { id: "tasks-board", hash: "#/tasks", action: "board" },
  { id: "task-detail", hash: "#/tasks/task-1" },
  { id: "task-detail-side", hash: "#/tasks/task-1", action: "side" },
  { id: "inbox", hash: "#/inbox" },
  { id: "inbox-detail", hash: "#/inbox", action: "inbox-select" },
  { id: "req-run", hash: "#/projects", action: "req-run" },
  { id: "req-run-detail", hash: "#/projects", action: "req-run-detail" },
  { id: "workflow-editor", hash: "#/workflows", action: "open-workflow" },
  { id: "float-chat", hash: "#/tasks", action: "fab" },
  { id: "agents", hash: "#/agents" },
  { id: "workflows", hash: "#/workflows" },
  { id: "stats", hash: "#/stats" },
  { id: "automation", hash: "#/automation" },
  { id: "settings", hash: "#/settings" },
  { id: "preview", hash: "#/preview" },
].filter((p) => !process.env.PAGES || process.env.PAGES.split(",").includes(p.id));

async function seed(page) {
  await page.evaluate(() => {
    const store = document.querySelector("#app").__vue_app__.config.globalProperties.$pinia._s.get("app");
    const now = new Date().toISOString();
    const statuses = ["backlog", "todo", "todo", "in_progress", "in_progress", "done", "blocked"];
    const titles = ["修复登录过期后跳转", "增加聊天导出为 Markdown", "设置页跟随系统主题", "Git 审查支持行内评论", "任务看板长按拖拽", "收件箱未读角标", "工作流审批节点"];
    store.data.sessions.push(...titles.map((_, i) => ({ id: `s-${i + 1}`, projectId: "req-login", projectIds: ["req-login"], title: titles[i], targetType: "agent", targetId: "miku", createdAt: now, updatedAt: now })));
    store.data.tasks = titles.map((title, i) => ({ id: `task-${i + 1}`, sessionId: `s-${i + 1}`, title, description: "", agentId: "miku", status: statuses[i], createdAt: now, updatedAt: now, labels: [], changedFileCount: i === 0 ? 2 : 0, changedFiles: i === 0 ? [{ workspaceId: "ws-login", filePath: "src/a.ts" }] : [], review: i === 0 ? "pending" : null }));
    store.data.inbox = titles.slice(0, 4).map((title, i) => ({ id: `in-${i + 1}`, sessionId: `s-${i + 1}`, projectId: "req-login", taskId: i % 2 ? `task-${i + 1}` : null, title, preview: "已完成修改，等待审查", status: i === 1 ? "needs_input" : "completed", read: i > 1, readMessageId: null, unreadCount: i > 1 ? 0 : 1, createdAt: now }));
    for (let i = 1; i <= 4; i++) {
      store.messages[`s-${i}`] = [
        { id: `m-${i}-1`, sessionId: `s-${i}`, role: "user", content: "请帮我看一下这个问题，顺便把 src/components/very/long/path/to/some/file/ComponentName.vue 里的逻辑整理一下", runId: null, failureReason: null, elapsedMs: null, messageKind: "message", quickActions: [], timeline: [], attachments: [], createdAt: now, agentId: null, audienceType: null, audienceId: null },
        { id: `m-${i}-2`, sessionId: `s-${i}`, role: "assistant", content: "已完成。修改如下：\n\n```ts\nexport function veryLongFunctionName(parameterOne: string, parameterTwo: number, parameterThree: boolean) { return parameterOne + parameterTwo; }\n```\n\n| 文件 | 改动 |\n| --- | --- |\n| src/a.ts | +3 |", runId: `r-${i}`, failureReason: null, elapsedMs: 3000, messageKind: "message", quickActions: [], timeline: [], attachments: [], createdAt: now, agentId: "miku", audienceType: null, audienceId: null },
      ];
    }
  });
}

async function act(page, action) {
  if (action === "board") {
    const toggle = page.locator(".task-view-toggle button").nth(1);
    if (await toggle.count()) await toggle.click();
  } else if (action === "side") {
    const btn = page.locator(".task-detail-props-btn, .inbox-float [aria-pressed]").first();
    if (await btn.count()) await btn.click().catch(() => {});
  } else if (action === "inbox-select") {
    await page.locator(".inbox-row, .inbox-list button, [data-inbox-id]").first().click().catch(() => {});
  } else if (action === "open-workflow") {
    await page.getByText("需求到上线").first().click().catch(() => {});
    await page.waitForTimeout(800);
  } else if (action === "req-run" || action === "req-run-detail") {
    await page.getByText("对话", { exact: true }).first().click().catch(() => {});
    if (action === "req-run-detail") {
      await page.waitForTimeout(500);
      await page.locator(".req-run-list button").first().click().catch(() => {});
    }
  } else if (action === "fab") {
    await page.locator(".chat-fab").first().click().catch(() => {});
  }
  await page.waitForTimeout(700);
}

const browser = await chromium.launch({ headless: true, channel: "chrome" });
for (const vp of VIEWPORTS) {
  const descriptor = vp.device ? devices[vp.device] : { deviceScaleFactor: 1 };
  const context = await browser.newContext({ ...descriptor, viewport: { width: vp.width, height: vp.height }, screen: { width: vp.width, height: vp.height }, colorScheme: "light" });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(`${BASE}/#/projects`);
  await page.waitForFunction(() => {
    const s = document.querySelector("#app")?.__vue_app__?.config?.globalProperties?.$pinia?._s?.get("app");
    return s && !s.loading && s.data;
  }, null, { timeout: 60000 });
  await seed(page);
  const dir = path.join(OUT, vp.id);
  await mkdir(dir, { recursive: true });
  for (const entry of PAGES) {
    await page.evaluate((h) => document.querySelector("#app").__vue_app__.config.globalProperties.$router.push(h.slice(1)), entry.hash);
    await page.waitForTimeout(600);
    if (entry.action) await act(page, entry.action);
    await page.screenshot({ path: path.join(dir, `${entry.id}.png`) });
    await page.keyboard.press("Escape").catch(() => {});
    await page.waitForTimeout(300);
    // 关闭可能打开的浮层
    await page.evaluate(() => document.querySelector(".floating-chat .chat-close, .floating-chat [data-close]")?.click());
  }
  if (errors.length) console.log(vp.id, "errors:", errors.slice(0, 5));
  await context.close();
}
await browser.close();
console.log("done", OUT);
