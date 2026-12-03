import { chromium } from "playwright";
import { mkdir } from "node:fs/promises";
import path from "node:path";
import { docsLocale, docsOut, docsUi } from "./docs-locale.mjs";

const BASE = `http://127.0.0.1:${process.env.MULTARA_MOCK_PORT || "1422"}`;
const OUT = docsOut();
const UI = docsUi();

async function prepare(page) {
  await page.goto(`${BASE}/#/projects`, { waitUntil: "domcontentloaded" });
  await page.waitForFunction(() => {
    const app = document.querySelector("#app")?.__vue_app__;
    const store = app?.config?.globalProperties?.$pinia?._s?.get("app");
    return Boolean(store?.data?.agents?.length);
  }, { timeout: 30_000 });
  await page.evaluate(async (language) => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    await store.saveSettings({ language, theme: "dark" });
    store.chatOpen = false;
  }, docsLocale());
}

async function shot(page, file) {
  await page.screenshot({ path: path.join(OUT, file) });
  console.log(file);
}

async function openCopyMenu(page, rowText) {
  const row = page.locator(".agent-directory-row", { hasText: rowText }).first();
  await row.getByLabel(UI.copyTo).click();
  await page.locator(".ds-select-option", { hasText: "Multara" }).first().waitFor({ timeout: 8_000 });
}

async function sendBubble(page, prompt, reply, replyMark) {
  const field = page.locator(".floating-chat.open .composer-field.is-empty");
  await field.click();
  await page.keyboard.insertText(prompt);
  await page.locator(".floating-chat.open button[type='submit'].send-button").click();
  await page.getByText("本地调度队列").last().waitFor({ timeout: 8_000 });
  await page.evaluate(({ prompt, reply }) => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    const sessionId = Object.keys(store.messages).find((id) =>
      (store.messages[id] ?? []).some((item) => item.role === "user" && item.content === prompt),
    );
    const list = sessionId ? store.messages[sessionId] : null;
    const assistant = list?.findLast((item) => item.role === "assistant");
    if (assistant) {
      assistant.content = reply;
      assistant.agentId = "miku";
    }
  }, { prompt, reply });
  await page.getByText(replyMark).waitFor({ timeout: 8_000 });
}

await mkdir(OUT, { recursive: true });
const browser = await chromium.launch({ headless: true, channel: "chrome" });
const page = await browser.newPage({
  viewport: { width: 1440, height: 900 },
  deviceScaleFactor: 1,
  colorScheme: "dark",
});

try {
  await prepare(page);

  await page.goto(`${BASE}/#/inbox`, { waitUntil: "domcontentloaded" });
  await page.getByText("登录过期后回到原来的页面").first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot(page, "inbox.png");

  await page.goto(`${BASE}/#/skills`, { waitUntil: "domcontentloaded" });
  await page.getByText("figma-to-code").first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot(page, "skills.png");
  await openCopyMenu(page, "figma-to-code");
  await page.waitForTimeout(200);
  await shot(page, "skills-copy.png");
  await page.keyboard.press("Escape");

  await page.goto(`${BASE}/#/mcp`, { waitUntil: "domcontentloaded" });
  await page.getByText("browser").first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot(page, "mcp.png");
  await openCopyMenu(page, "browser");
  await page.waitForTimeout(200);
  await shot(page, "mcp-copy.png");
  await page.keyboard.press("Escape");

  await page.locator(".chat-fab").click();
  await page.locator(".floating-chat.open .composer-field.is-empty").waitFor({ timeout: 8_000 });
  await sendBubble(page, UI.skillPrompt, UI.skillReply, UI.skillReplyMark);
  await page.waitForTimeout(300);
  await shot(page, "bubble-skill.png");
  await sendBubble(page, UI.mcpPrompt, UI.mcpReply, UI.mcpReplyMark);
  await page.waitForTimeout(300);
  await shot(page, "bubble-mcp.png");
  await page.evaluate(() => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    store.chatOpen = false;
    for (const key of Object.keys(store.messages)) delete store.messages[key];
  });

  await page.goto(`${BASE}/#/agents`, { waitUntil: "domcontentloaded" });
  await page.getByText("Miku", { exact: true }).first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(1200);
  await page.locator(".chat-fab").click();
  await page.locator(".floating-chat.open .composer-field.is-empty").waitFor({ timeout: 8_000 });
  await sendBubble(page, UI.prompt, UI.reply, UI.replyMark);
  await page.evaluate((agentDesc) => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    const source = store.data.agents.find((item) => item.id === "lin");
    if (source && !store.data.agents.some((item) => item.id === "linxia")) {
      store.data.agents.push({
        id: "linxia",
        name: "林夏",
        avatar: source.avatar,
        description: agentDesc,
        instructions: agentDesc,
        runtimeId: source.runtimeId,
        model: source.model || "auto",
        maxConcurrentTasks: source.maxConcurrentTasks,
        skillIds: [],
        mcpIds: [],
        systemKey: null,
        systemInstructions: null,
      });
    }
  }, UI.agentDesc);
  await page.waitForTimeout(300);
  await shot(page, "bubble-agent.png");
  await page.evaluate(() => {
    document.querySelector("#app").__vue_app__.config.globalProperties.$pinia._s.get("app").chatOpen = false;
  });

  await page.evaluate(async () => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    if (!store.data.agents.some((item) => item.id === "linxia")) {
      throw new Error(store.data.agents.map((item) => item.id).join(","));
    }
    await app.config.globalProperties.$router.push("/agents/linxia");
  });
  await page.getByText("林夏", { exact: true }).first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot(page, "agent-created.png");
  await page.locator(".sidebar").getByText(UI.capabilities, { exact: true }).click();
  await page.getByRole("tab", { name: UI.instructions, exact: true }).click();
  await page.waitForTimeout(300);
  await shot(page, "agent-instructions.png");
  await page.getByRole("tab", { name: "Skills", exact: true }).click();
  await page.waitForTimeout(300);
  await shot(page, "agent-skills.png");
  await page.getByRole("tab", { name: "MCP", exact: true }).click();
  await page.waitForTimeout(300);
  await shot(page, "agent-mcp.png");
  await page.getByRole("tab", { name: "Skills", exact: true }).click();
  await page.locator("input.ds-switch[aria-label='figma-to-code']").waitFor({ timeout: 8_000 });
  await page.evaluate(() => {
    const input = document.querySelector("input.ds-switch[aria-label='figma-to-code']");
    let node = input;
    while (node) {
      const draft = node.__vueParentComponent?.setupState?.draft;
      if (draft?.skillIds) {
        draft.skillIds = ["figma-to-code"];
        return;
      }
      node = node.parentElement;
    }
    throw new Error("agent draft not found");
  });
  await page.waitForTimeout(300);
  await shot(page, "agent-skills-on.png");

  await page.evaluate(() => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    store.chatOpen = false;
    for (const key of Object.keys(store.messages)) delete store.messages[key];
  });
  await page.evaluate(async () => {
    const app = document.querySelector("#app").__vue_app__;
    await app.config.globalProperties.$router.push("/squads");
  });
  await page.getByText("产品开发小队", { exact: true }).waitFor({ timeout: 15_000 });
  await page.waitForTimeout(1200);
  await page.locator(".chat-fab").click();
  await page.locator(".floating-chat.open .composer-field.is-empty").waitFor({ timeout: 8_000 });
  await sendBubble(page, UI.squadPrompt, UI.squadReply, UI.squadReplyMark);
  await page.evaluate(({ agentDesc, squadName, squadDesc }) => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    const source = store.data.agents.find((item) => item.id === "lin");
    if (source && !store.data.agents.some((item) => item.id === "linxia")) {
      store.data.agents.push({
        id: "linxia",
        name: "林夏",
        avatar: source.avatar,
        description: agentDesc,
        instructions: agentDesc,
        runtimeId: source.runtimeId,
        model: source.model || "auto",
        maxConcurrentTasks: source.maxConcurrentTasks,
        skillIds: [],
        mcpIds: [],
        systemKey: null,
        systemInstructions: null,
      });
    }
    if (!store.data.squads.some((item) => item.id === "ui-squad")) {
      store.data.squads.push({
        id: "ui-squad",
        name: squadName,
        description: squadDesc,
        instructions: squadDesc,
        leaderAgentId: "linxia",
        memberAgentIds: ["linxia", "lin"],
      });
    }
  }, { agentDesc: UI.agentDesc, squadName: UI.squadName, squadDesc: UI.squadDesc });
  await page.waitForTimeout(300);
  await shot(page, "bubble-squad.png");
  await page.evaluate(async () => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    store.chatOpen = false;
    if (!store.data.squads.some((item) => item.id === "ui-squad")) {
      throw new Error(store.data.squads.map((item) => item.id).join(","));
    }
    await app.config.globalProperties.$router.push("/squads/ui-squad");
  });
  await page.getByText(UI.squadName, { exact: true }).first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot(page, "squad-created.png");
  await page.getByRole("tab", { name: UI.squadGuide, exact: true }).click();
  await page.waitForTimeout(300);
  await shot(page, "squad-instructions.png");
  await page.evaluate(async () => {
    const app = document.querySelector("#app").__vue_app__;
    await app.config.globalProperties.$router.push("/agents/linxia");
  });
  await page.getByText("林夏", { exact: true }).first().waitFor({ timeout: 15_000 });
  await page.locator(".sidebar").getByText(UI.capabilities, { exact: true }).click();
  await page.getByRole("tab", { name: UI.instructions, exact: true }).click();
  await page.waitForTimeout(300);
  await shot(page, "squad-leader.png");

  await page.goto(`${BASE}/#/tasks`, { waitUntil: "domcontentloaded" });
  await page.getByText("登录过期后回到原来的页面", { exact: true }).waitFor({ timeout: 15_000 });
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await page.keyboard.press("Alt+KeyC");
  await page.locator(".task-create-dialog").waitFor({ timeout: 8_000 });
  await page.getByText(UI.createTask).first().waitFor({ timeout: 8_000 });
  await page.waitForTimeout(300);
  await shot(page, "task-create.png");
  await page.evaluate(() => {
    document.querySelector("#app").__vue_app__.config.globalProperties.$pinia._s.get("app").closeTaskCreate();
  });
  await page.locator(".task-create-dialog").waitFor({ state: "detached", timeout: 8_000 });

  await page.evaluate(async () => {
    const app = document.querySelector("#app").__vue_app__;
    await app.config.globalProperties.$router.push("/tasks/task-1");
  });
  await page.locator(".inbox-float").waitFor({ timeout: 15_000 });
  await page.locator(".task-issue-title").waitFor({ timeout: 15_000 });
  const taskRail = page.locator(".inbox-float button");
  await taskRail.nth(0).click();
  await page.locator(".inbox-stage").waitFor({ timeout: 8_000 });
  await page.waitForTimeout(400);
  await shot(page, "task-properties.png");
  await taskRail.nth(1).click();
  await page.waitForTimeout(400);
  await shot(page, "task-browser.png");
  await taskRail.nth(2).click();
  await page.waitForTimeout(400);
  await shot(page, "task-canvas.png");
  await taskRail.nth(3).click();
  await page.locator(".inbox-chat-terminal").waitFor({ timeout: 8_000 });
  await page.waitForTimeout(400);
  await shot(page, "task-terminal.png");

  await page.goto(`${BASE}/#/projects`, { waitUntil: "domcontentloaded" });
  await page.getByRole("tab", { name: UI.chatMode, exact: true }).click();
  await page.locator(".req-run-rail").waitFor({ timeout: 15_000 });
  await page.locator(".inbox-float").waitFor({ timeout: 15_000 });
  if (await page.locator(".inbox-chat-terminal").count()) {
    await page.locator(".inbox-float button").last().click();
    await page.locator(".inbox-chat-terminal").waitFor({ state: "detached", timeout: 8_000 });
  }
  const projectRail = page.locator(".inbox-float button");
  await projectRail.nth(0).click();
  await page.locator(".inbox-stage").waitFor({ timeout: 8_000 });
  await page.waitForTimeout(400);
  await shot(page, "task-changes.png");
  await projectRail.nth(1).click();
  await page.waitForTimeout(400);
  await shot(page, "task-uncommitted.png");
  await projectRail.nth(2).click();
  await page.waitForTimeout(400);
  await shot(page, "task-files.png");

  await page.getByRole("button", { name: UI.newProject }).first().click();
  await page.locator(".requirement-create-modal").waitFor({ timeout: 8_000 });
  await page.evaluate(() => {
    let current = document.querySelector(".requirement-create-modal").__vueParentComponent;
    while (current) {
      const state = current.setupState;
      if (state && "draftWorkspaces" in state) {
        state.projectName = "登录过期后回到原来的页面";
        state.draftWorkspaces = [
          {
            name: "前端",
            path: "~/work/前端",
            kind: "git",
            branches: ["main", "develop"],
            currentBranch: "main",
            gitMode: "worktree-new",
            baseRef: "main",
            checkoutName: "feat/login",
          },
          {
            name: "后端",
            path: "~/work/后端",
            kind: "git",
            branches: ["main"],
            currentBranch: "main",
            gitMode: "current",
            baseRef: "main",
            checkoutName: "main",
          },
        ];
        return;
      }
      current = current.parent;
    }
    throw new Error("requirement draft not found");
  });
  await page.waitForTimeout(300);
  await shot(page, "req-create.png");
  await page.evaluate(() => {
    let current = document.querySelector(".requirement-create-modal")?.__vueParentComponent;
    while (current) {
      const state = current.setupState;
      if (state && "showCreate" in state) {
        state.showCreate = false;
        return;
      }
      current = current.parent;
    }
  });
  await page.locator(".requirement-create-modal").waitFor({ state: "detached", timeout: 8_000 });

  await page.evaluate((instructions) => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    const source = store.data.agents.find((item) => item.id === "lin");
    let agent = store.data.agents.find((item) => item.id === "linxia");
    if (!agent && source) {
      agent = {
        id: "linxia",
        name: "林夏",
        avatar: source.avatar,
        description: instructions,
        instructions,
        runtimeId: source.runtimeId,
        model: source.model || "auto",
        maxConcurrentTasks: source.maxConcurrentTasks,
        skillIds: [],
        mcpIds: [],
        systemKey: null,
        systemInstructions: null,
      };
      store.data.agents.push(agent);
    }
    if (agent) {
      agent.instructions = instructions;
      agent.description = instructions;
    }
  }, UI.reqInstructions);
  await page.evaluate(async () => {
    const app = document.querySelector("#app").__vue_app__;
    await app.config.globalProperties.$router.push("/agents/linxia");
  });
  await page.getByText("林夏", { exact: true }).first().waitFor({ timeout: 15_000 });
  await page.locator(".sidebar").getByText(UI.capabilities, { exact: true }).click();
  await page.getByRole("tab", { name: UI.instructions, exact: true }).click();
  await page.waitForTimeout(300);
  await shot(page, "req-agent.png");

  await page.evaluate((instructions) => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    store.chatOpen = false;
    for (const key of Object.keys(store.messages)) delete store.messages[key];
    const source = store.data.agents.find((item) => item.id === "lin");
    if (source && !store.data.agents.some((item) => item.id === "linxia")) {
      store.data.agents.push({
        id: "linxia",
        name: "林夏",
        avatar: source.avatar,
        description: instructions,
        instructions,
        runtimeId: source.runtimeId,
        model: source.model || "auto",
        maxConcurrentTasks: source.maxConcurrentTasks,
        skillIds: [],
        mcpIds: [],
        systemKey: null,
        systemInstructions: null,
      });
    }
  }, UI.reqInstructions);
  await page.locator(".chat-fab").click();
  await page.locator(".floating-chat.open .composer-field.is-empty").waitFor({ timeout: 8_000 });
  const bubbleField = page.locator(".floating-chat.open .composer-field.is-empty");
  await bubbleField.click();
  await page.keyboard.type("@");
  await page.locator(".composer-suggest-menu").waitFor({ timeout: 8_000 });
  await page.evaluate((instructions) => {
    const store = document.querySelector("#app").__vue_app__.config.globalProperties.$pinia._s.get("app");
    const source = store.data.agents.find((item) => item.id === "lin");
    if (source && !store.data.agents.some((item) => item.id === "linxia")) {
      store.data.agents.push({
        id: "linxia",
        name: "林夏",
        avatar: source.avatar,
        description: instructions,
        instructions,
        runtimeId: source.runtimeId,
        model: source.model || "auto",
        maxConcurrentTasks: source.maxConcurrentTasks,
        skillIds: [],
        mcpIds: [],
        systemKey: null,
        systemInstructions: null,
      });
    }
  }, UI.reqInstructions);
  await page.locator(".composer-suggest-menu nav button", { hasText: UI.mentionAgents }).click();
  const mentionSearch = page.locator(".composer-suggest-menu input");
  await mentionSearch.fill("林夏");
  await page.locator(".composer-suggest-menu .ds-select-option", { hasText: "林夏" }).first().click();
  await page.keyboard.insertText(UI.reqPrompt);
  await page.locator(".floating-chat.open button[type='submit'].send-button").click();
  await page.getByText("本地调度队列").last().waitFor({ timeout: 8_000 });
  await page.evaluate(({ prompt, reply }) => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    const sessionId = Object.keys(store.messages).find((id) =>
      (store.messages[id] ?? []).some((item) => item.role === "user" && String(item.content).includes(prompt.slice(0, 12))),
    );
    const list = sessionId ? store.messages[sessionId] : null;
    const assistant = list?.findLast((item) => item.role === "assistant");
    if (assistant) {
      assistant.content = reply;
      assistant.agentId = "linxia";
    }
  }, { prompt: UI.reqPrompt, reply: UI.reqReply });
  await page.getByText(UI.reqReplyMark).waitFor({ timeout: 8_000 });
  await page.waitForTimeout(300);
  await shot(page, "req-bubble.png");
  await page.evaluate(() => {
    document.querySelector("#app").__vue_app__.config.globalProperties.$pinia._s.get("app").chatOpen = false;
  });

  await page.goto(`${BASE}/#/projects`, { waitUntil: "domcontentloaded" });
  await page.getByRole("tab", { name: UI.chatMode, exact: true }).click();
  await page.locator(".inbox-float").waitFor({ timeout: 15_000 });
  if (await page.locator(".inbox-chat-terminal").count()) {
    await page.locator(".inbox-float button").last().click();
    await page.locator(".inbox-chat-terminal").waitFor({ state: "detached", timeout: 8_000 });
  }
  await page.locator(".inbox-float button").nth(0).click();
  await page.locator(".inbox-stage").waitFor({ timeout: 8_000 });
  await page.locator(".inbox-stage button .codicon-ellipsis").first().click();
  await page.getByText(UI.mergeInto).click();
  await page.locator(".merge-dialog").waitFor({ timeout: 8_000 });
  await page.evaluate(() => {
    let current = document.querySelector(".merge-dialog").__vueParentComponent;
    while (current) {
      const state = current.setupState;
      if (state && "previewError" in state) {
        state.previewError = "";
        return;
      }
      current = current.parent;
    }
  });
  await page.locator(".merge-branch-name", { hasText: /^main$/ }).click();
  await page.locator(".merge-dialog").getByText(UI.fastForward, { exact: true }).first().waitFor({ timeout: 8_000 });
  await page.waitForTimeout(300);
  await shot(page, "req-merge.png");
  await page.keyboard.press("Escape");
  await page.locator(".merge-dialog").waitFor({ state: "detached", timeout: 8_000 }).catch(() => {});
  if (!(await page.locator(".inbox-stage").count())) {
    await page.locator(".inbox-float button").nth(0).click();
    await page.locator(".inbox-stage").waitFor({ timeout: 8_000 });
  }
  await page.evaluate(() => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    store.data.mergeSessions = [{
      id: "merge-release",
      projectId: "req-login",
      sessionId: "s-login",
      workspaceId: "ws-login",
      sourceWorkspaceId: "ws-login",
      sourceLabel: "feature/login",
      targetBranch: "release",
      targetRemote: "origin",
      push: false,
      conflicts: ["src/auth.ts", "src/login.vue"],
      createdAt: new Date().toISOString(),
    }];
    const conflicts = [
      { path: "src/auth.ts", indexStatus: "U", worktreeStatus: "U", staged: false },
      { path: "src/login.vue", indexStatus: "U", worktreeStatus: "U", staged: false },
    ];
    const node = document.querySelector(".source-control-panel");
    let current = node?.__vueParentComponent ?? null;
    const names = [];
    while (current) {
      const name = current.type?.name || current.type?.__name || "?";
      if (name === "SourceControlPanel") {
        const state = current.setupState;
        const list = state?.repositories;
        if (Array.isArray(list)) {
          state.repositories = list.map((item) => (
            item.workspaceId === "ws-login" ? { ...item, merging: true, changes: conflicts } : item
          ));
          names.push(state.repositories.find((item) => item.workspaceId === "ws-login")?.changes.map((file) => file.path).join("|"));
        } else {
          names.push(`repos:${typeof list}`);
        }
      }
      current = current.parent;
    }
    return names;
  });
  await page.getByText(UI.aiResolve).waitFor({ timeout: 8_000 });
  await page.waitForTimeout(300);
  await shot(page, "req-conflict.png");

  await page.evaluate(async (pairs) => {
    const store = document.querySelector("#app").__vue_app__.config.globalProperties.$pinia._s.get("app");
    const sessionId = "welcome";
    store.addOpenSessionTab("req-login", sessionId);
    await store.selectSession(sessionId);
    const list = store.messages[sessionId] ?? [];
    const sample = list.find((item) => item.role === "user") || {
      id: "sample",
      sessionId,
      role: "user",
      content: "",
      runId: null,
      failureReason: null,
      elapsedMs: null,
      messageKind: "message",
      quickActions: [],
      timeline: [],
    };
    const miku = store.data.agents.find((item) => item.id === "miku");
    if (miku && !store.data.agents.some((item) => item.id === "linxia")) {
      store.data.agents.push({ ...miku, id: "linxia", name: "林夏" });
    }
    const agentIds = ["linxia", "nova", "qiu", "reviewer", "yue"];
    const next = [];
    pairs.forEach(([prompt, reply], index) => {
      next.push({
        ...sample,
        id: crypto.randomUUID(),
        sessionId,
        role: "user",
        content: prompt,
        agentId: null,
        timeline: [],
        quickActions: [],
      });
      next.push({
        ...sample,
        id: crypto.randomUUID(),
        sessionId,
        role: "assistant",
        content: reply,
        agentId: agentIds[index],
        timeline: [],
        quickActions: [],
      });
    });
    store.messages[sessionId] = next;
    const close = document.querySelector(".inbox-stage")?.__vueParentComponent?.setupState?.closeStage;
    if (close) await close();
  }, UI.handoff);
  await page.setViewportSize({ width: 1440, height: 1080 });
  const handoff = page.getByText(UI.handoff[0][0]);
  await handoff.waitFor({ state: "attached", timeout: 8_000 });
  await page.evaluate(() => {
    const node = document.querySelector(".chat-surface .inbox-thread");
    const scroller = node?.querySelector(".vs-scroll");
    if (scroller) scroller.scrollTop = 0;
  });
  await page.waitForTimeout(400);
  await shot(page, "req-handoff.png");
  await page.setViewportSize({ width: 1440, height: 900 });

  await page.goto(`${BASE}/#/channels`, { waitUntil: "domcontentloaded" });
  await page.getByRole("button", { name: UI.addChannel }).waitFor({ timeout: 15_000 });
  await page.setViewportSize({ width: 1440, height: 1200 });
  await page.evaluate(() => {
    const state = document.querySelector(".channels-page").__vueParentComponent.setupState;
    const createdAt = new Date(Date.now() - 36 * 60_000).toISOString();
    state.installations = [
      {
        id: "ch-feishu",
        channelType: "feishu",
        name: "前端助手",
        appId: "cli_a1",
        region: "feishu",
        botName: "Multara",
        groupEnabled: true,
        pairingCode: "482913",
        pairingRequired: true,
        enabled: true,
        status: "connected",
        hasSecret: true,
        defaultTargetType: "agent",
        defaultTargetId: "miku",
      },
      {
        id: "ch-tg",
        channelType: "telegram",
        name: "值班机器人",
        appId: "123456:token",
        region: "feishu",
        botName: "duty_bot",
        groupEnabled: true,
        pairingCode: "105728",
        pairingRequired: true,
        enabled: true,
        status: "connected",
        hasSecret: true,
      },
      {
        id: "ch-wx",
        channelType: "weixin",
        name: "我的微信",
        appId: "",
        region: "feishu",
        botName: null,
        groupEnabled: false,
        pairingCode: "330194",
        pairingRequired: true,
        enabled: true,
        status: "connected",
        hasSecret: true,
      },
    ];
    state.users["ch-feishu"] = [
      { channelUserId: "ou_lin", displayName: "林澄", role: "user", createdAt, note: "", targetType: "agent", targetId: "miku" },
      { channelUserId: "ou_zhou", displayName: "周宁", role: "user", createdAt, note: "", targetType: "squad", targetId: "preview-squad" },
    ];
    state.users["ch-wx"] = [
      { channelUserId: "wx_me", displayName: "林澄", role: "owner", createdAt, note: "", targetType: "agent", targetId: "lin" },
    ];
    state.groups["ch-feishu"] = [
      { chatId: "oc_front", displayName: "前端群", createdAt, note: "", targetType: "agent", targetId: "lin" },
    ];
    state.groups["ch-tg"] = [
      { chatId: "-100123", displayName: "oncall", createdAt, note: "", targetType: "agent", targetId: "nova" },
    ];
  });
  await page.waitForTimeout(300);
  await shot(page, "channel-list.png");
  await page.locator(".channel-users-toggle", { hasText: UI.channelUsers }).first().click();
  await page.getByText("林澄").first().waitFor({ timeout: 8_000 });
  await page.waitForTimeout(300);
  await shot(page, "channel-users.png");
  await page.locator(".channel-users-toggle", { hasText: UI.channelUsers }).first().click();
  await page.locator(".channel-users-toggle", { hasText: UI.channelGroups }).first().click();
  await page.waitForTimeout(400);
  await page.evaluate(() => {
    const state = document.querySelector(".channels-page").__vueParentComponent.setupState;
    const createdAt = new Date(Date.now() - 36 * 60_000).toISOString();
    state.groups["ch-feishu"] = [
      { chatId: "oc_front", displayName: "前端群", createdAt, note: "", targetType: "agent", targetId: "lin" },
    ];
    state.groups["ch-tg"] = [
      { chatId: "-100123", displayName: "oncall", createdAt, note: "", targetType: "agent", targetId: "nova" },
    ];
  });
  await page.getByText("前端群").waitFor({ timeout: 8_000 });
  await page.waitForTimeout(300);
  await shot(page, "channel-groups.png");
  await page.getByRole("button", { name: UI.defaultPermissions }).first().click();
  await page.getByText(UI.permApp).waitFor({ timeout: 8_000 });
  await page.waitForTimeout(300);
  await shot(page, "channel-grant.png");
  await page.keyboard.press("Escape");
  await page.locator(".modal-backdrop").waitFor({ state: "detached", timeout: 5_000 }).catch(() => {});
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.getByRole("button", { name: UI.addChannel }).click();
  await page.getByText(UI.channelBrand).first().waitFor({ timeout: 10_000 });
  await page.waitForTimeout(300);
  await shot(page, "channels.png");
  await page.keyboard.press("Escape");
  await page.locator(".modal-backdrop").waitFor({ state: "detached", timeout: 5_000 }).catch(() => {});

  const qr = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 29 29"><rect width="29" height="29" fill="#fff"/><path fill="#111" d="M2 2h9v9H2zm16 0h9v9h-9zM2 18h9v9H2zm2 2h5v5H4zm16-16h5v5h-5zm-16 0h5v5H4zm10 4h3v3h-3zm-2 6h5v2h-2v3h-3zm8 2h5v5h-5zm-4 4h3v3h-3z"/></svg>`;
  await page.goto(`${BASE}/#/remote`, { waitUntil: "domcontentloaded" });
  await page.getByRole("tab", { name: UI.hostTab }).click();
  await page.waitForTimeout(500);
  await page.evaluate((code) => {
    const root = document.querySelector(".remote-page").__vueParentComponent;
    let host = null;
    const walk = (vnode) => {
      if (!vnode || host) return;
      if (Array.isArray(vnode)) {
        vnode.forEach(walk);
        return;
      }
      if (vnode.component?.setupState && "webRunning" in vnode.component.setupState) host = vnode.component.setupState;
      if (vnode.component) walk(vnode.component.subTree);
      if (Array.isArray(vnode.children)) walk(vnode.children);
    };
    walk(root.subTree);
    if (!host) throw new Error("host panel not found");
    host.error = "";
    host.port = "43130";
    host.webRunning = true;
    host.expiresAt = Date.now() + 280_000;
    host.status = {
      enabled: true,
      running: true,
      port: 43130,
      addresses: ["192.168.1.20"],
      networks: [{ interface: "Ethernet", address: "192.168.1.20", cidr: "192.168.1.0/24", allowed: true }],
      allowOther: false,
      fingerprint: "a1b2c3d4e5f678901122334455667788",
      fingerprintShort: "a1b2c3d4",
    };
    host.pairing = {
      code: "482913",
      expiresInSecs: 300,
      link: "multara://pair?address=192.168.1.20&port=43130&code=482913",
      qrSvg: code,
      fingerprint: "a1b2c3d4e5f678901122334455667788",
    };
  }, qr);
  await page.getByText(UI.hostModeTitle).waitFor({ timeout: 8_000 });
  await page.waitForTimeout(400);
  await page.evaluate((code) => {
    const root = document.querySelector(".remote-page").__vueParentComponent;
    let web = null;
    const walk = (vnode) => {
      if (!vnode || web) return;
      if (Array.isArray(vnode)) {
        vnode.forEach(walk);
        return;
      }
      if (vnode.component?.setupState && "httpsKey" in vnode.component.setupState) web = vnode.component.setupState;
      if (vnode.component) walk(vnode.component.subTree);
      if (Array.isArray(vnode.children)) walk(vnode.children);
    };
    walk(root.subTree);
    if (!web) throw new Error("web access not found");
    web.error = "";
    web.port = "43131";
    web.status = {
      enabled: true,
      running: true,
      port: 43131,
      https: false,
      fingerprint: null,
      fingerprintShort: null,
      error: null,
      addresses: [{
        address: "192.168.1.20",
        cidr: "192.168.1.0/24",
        interface: "Ethernet",
        url: "http://192.168.1.20:43131/?pair=482913",
        qrSvg: code,
      }],
    };
  }, qr);
  await page.getByText(UI.webAccess).waitFor({ timeout: 8_000 });
  await page.getByText("482913").waitFor({ timeout: 8_000 });
  await page.setViewportSize({ width: 1440, height: 1400 });
  await page.evaluate(() => {
    document.querySelector(".remote-host-stack")?.scrollIntoView({ block: "start" });
  });
  await page.waitForTimeout(300);
  await shot(page, "device-host.png");
  await page.evaluate((title) => {
    const node = [...document.querySelectorAll("strong")].find((item) => item.textContent.trim() === title);
    node?.scrollIntoView({ block: "start" });
  }, UI.webAccess);
  await page.waitForTimeout(300);
  await shot(page, "device-web.png");
  await page.evaluate(() => {
    document.querySelector(".remote-code")?.scrollIntoView({ block: "center" });
  });
  await page.waitForTimeout(300);
  await shot(page, "device-pair.png");
  await page.setViewportSize({ width: 1440, height: 900 });

  await page.goto(`${BASE}/#/remote?tab=hosts`, { waitUntil: "domcontentloaded" });
  const hostsTab = page.getByRole("tab", { name: UI.hostsTab });
  if (await hostsTab.count()) await hostsTab.click();
  await page.locator(`input[aria-label='${UI.hostName}']`).first().waitFor({ timeout: 15_000 });
  await page.waitForFunction(() => {
    const input = document.querySelector("input[aria-label]");
    return input instanceof HTMLInputElement && input.value.includes("林澄");
  }, { timeout: 15_000 });
  await page.waitForTimeout(500);
  await shot(page, "remote.png");
  await page.getByRole("button", { name: UI.addHost }).click();
  await page.locator(".domain-modal").waitFor({ timeout: 8_000 });
  await page.evaluate(() => {
    let current = document.querySelector(".domain-modal").__vueParentComponent;
    while (current) {
      if (current.setupState?.form) {
        Object.assign(current.setupState.form, {
          address: "192.168.1.20",
          port: 43130,
          code: "482913",
          deviceName: "Studio",
        });
        return;
      }
      current = current.parent;
    }
    throw new Error("add host form not found");
  });
  await page.waitForTimeout(300);
  await shot(page, "device-add.png");
  await page.keyboard.press("Escape");
  await page.locator(".domain-modal").waitFor({ state: "detached", timeout: 5_000 }).catch(() => {});

  await page.setViewportSize({ width: 390, height: 844 });
  await page.keyboard.press("Escape");
  await page.goto(`${BASE}/#/inbox`, { waitUntil: "domcontentloaded" });
  await page.getByText(UI.inbox).first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(500);
  await shot(page, "screen-phone.png");

  await page.setViewportSize({ width: 1024, height: 768 });
  await page.goto(`${BASE}/#/tasks`, { waitUntil: "domcontentloaded" });
  await page.getByText(UI.tasks).first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(500);
  await shot(page, "screen-tablet.png");
} finally {
  await browser.close();
}
