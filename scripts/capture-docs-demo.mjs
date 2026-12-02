import { chromium } from "playwright";
import { mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { spawn } from "node:child_process";
import { docsLocale, docsOut, docsUi } from "./docs-locale.mjs";

const PORT = process.env.MULTARA_MOCK_PORT || "1422";
const RIGHT_PANEL_WIDTH = 520;
const BASE = `http://127.0.0.1:${PORT}`;
const OUT = docsOut();
const UI = docsUi();
const FRAMES = path.join(OUT, ".demo-frames");
const FRAME_RATE = 12;
const marks = [];

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function isServerUp() {
  try {
    const response = await fetch(BASE, { method: "GET" });
    return response.ok;
  } catch {
    return false;
  }
}

async function waitForServer() {
  const started = Date.now();
  while (Date.now() - started < 60_000) {
    if (await isServerUp()) return;
    await sleep(400);
  }
  throw new Error(`打不开 ${BASE}`);
}

async function findFfmpeg(dir) {
  const entries = await readdir(dir, { withFileTypes: true });
  const versions = entries
    .filter((entry) => entry.isDirectory() && entry.name.startsWith("ffmpeg-"))
    .map((entry) => entry.name)
    .sort();
  const newest = versions.at(-1);
  if (!newest) return "";
  const nested = await readdir(path.join(dir, newest));
  const bin = nested.find((name) => name.startsWith("ffmpeg"));
  return bin ? path.join(dir, newest, bin) : "";
}

async function encode(ffmpeg, frames, output) {
  const first = await readFile(frames[0]);
  return new Promise((resolve, reject) => {
    const child = spawn(ffmpeg, [
      "-y",
      "-analyzeduration",
      "10000000",
      "-probesize",
      "5000000",
      "-framerate",
      String(FRAME_RATE),
      "-f",
      "image2pipe",
      "-c:v",
      "mjpeg",
      "-i",
      "pipe:0",
      "-vf",
      "scale=iw:-2",
      "-c:v",
      "libvpx-vp9",
      "-crf",
      "18",
      "-b:v",
      "0",
      "-pix_fmt",
      "yuv420p",
      "-deadline",
      "good",
      "-cpu-used",
      "2",
      output,
    ], { stdio: ["pipe", "inherit", "inherit"] });
    child.stdin.on("error", () => {});
    child.on("error", reject);
    child.on("exit", (code) => {
      if (code === 0) resolve();
      else reject(new Error(`${path.basename(ffmpeg)} 退出 ${code}`));
    });
    child.stdin.write(first);
    const write = async () => {
      for (const file of frames.slice(1)) {
        const chunk = await readFile(file);
        const ok = child.stdin.write(chunk);
        if (!ok) await new Promise((resume) => child.stdin.once("drain", resume));
      }
      child.stdin.end();
    };
    write().catch(reject);
  });
}

async function startMock() {
  const child = spawn("pnpm", ["exec", "vite", "--port", PORT, "--strictPort"], {
    cwd: path.resolve("."),
    stdio: ["ignore", "pipe", "pipe"],
    env: { ...process.env, MULTARA_MOCK: "1" },
    shell: true,
  });
  child.stdout?.on("data", (chunk) => process.stdout.write(String(chunk)));
  child.stderr?.on("data", (chunk) => process.stderr.write(String(chunk)));
  await waitForServer();
  return child;
}

async function prepare(page) {
  await page.addInitScript((width) => {
    localStorage.setItem("multara.workspace.rightWidth", String(width));
  }, RIGHT_PANEL_WIDTH);
  await page.goto(`${BASE}/#/projects`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#app", { timeout: 30_000 });
  await page.waitForFunction(() => {
    const app = document.querySelector("#app")?.__vue_app__;
    const store = app?.config?.globalProperties?.$pinia?._s?.get("app");
    return Boolean(store?.data?.agents?.length);
  }, { timeout: 30_000 });
  await page.evaluate(async (language) => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    await store.saveSettings({ language, theme: "dark" });
  }, docsLocale());
  await page.goto(`${BASE}/#/projects/req-login`, { waitUntil: "domcontentloaded" });
  await page.locator(".workbench").waitFor({ timeout: 20_000 });
  await page.locator(`.composer-field[data-placeholder*='${UI.placeholder}']`).waitFor({ timeout: 20_000 });
  await page.evaluate(() => {
    const app = document.querySelector("#app").__vue_app__;
    const store = app.config.globalProperties.$pinia._s.get("app");
    store.messages.welcome = [];
    const session = store.data?.sessions?.find((item) => item.id === "welcome");
    if (session) {
      session.targetType = "agent";
      session.targetId = "miku";
    }
  });
}

async function armCursor(page) {
  await page.evaluate(() => {
    const host = document.querySelector(".workbench");
    if (!host || document.getElementById("demo-cursor")) return;
    const style = document.createElement("style");
    style.textContent = `
      .workbench { position: relative; }
      .project-chat .chat-composer.footer-on-focus .composer-footer { display: flex !important; }
      #demo-cursor {
        position: absolute;
        z-index: 80;
        width: 16px;
        height: 16px;
        border-radius: 50%;
        background: #fff;
        box-shadow: 0 0 0 7px rgb(62 207 142 / 40%);
        pointer-events: none;
        transform: translate(-50%, -50%);
      }
      .demo-ripple {
        position: absolute;
        z-index: 79;
        width: 18px;
        height: 18px;
        border: 2px solid #3ecf8e;
        border-radius: 50%;
        pointer-events: none;
        transform: translate(-50%, -50%);
        animation: demo-ripple 0.5s ease-out forwards;
      }
      @keyframes demo-ripple {
        to { transform: translate(-50%, -50%) scale(3.4); opacity: 0; }
      }
    `;
    document.head.appendChild(style);
    const cursor = document.createElement("div");
    cursor.id = "demo-cursor";
    host.appendChild(cursor);
    const place = (node, x, y) => {
      const rect = host.getBoundingClientRect();
      node.style.left = `${x - rect.left}px`;
      node.style.top = `${y - rect.top}px`;
    };
    window.__demoCursor = (x, y) => place(cursor, x, y);
    window.__demoRipple = (x, y) => {
      const dot = document.createElement("div");
      dot.className = "demo-ripple";
      place(dot, x, y);
      host.appendChild(dot);
      dot.addEventListener("animationend", () => dot.remove());
    };
  });
}

async function capture() {
  await waitForServer();
  await rm(FRAMES, { recursive: true, force: true });
  await mkdir(FRAMES, { recursive: true });
  const browser = await chromium.launch({ headless: true, channel: "chrome" });
  const page = await browser.newPage({
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 2,
    colorScheme: "dark",
  });
  let frame = 0;
  const cursor = { x: 240, y: 180 };

  async function shoot(count = 1) {
    const target = page.locator(".workbench");
    for (let index = 0; index < count; index += 1) {
      frame += 1;
      const name = String(frame).padStart(4, "0");
      await target.screenshot({ path: path.join(FRAMES, `frame-${name}.jpg`), type: "jpeg", quality: 92 });
    }
  }

  async function point(x, y) {
    await page.mouse.move(x, y);
    await page.evaluate(([px, py]) => window.__demoCursor(px, py), [x, y]);
    cursor.x = x;
    cursor.y = y;
  }

  async function glide(x, y) {
    const steps = 8;
    for (let step = 1; step <= steps; step += 1) {
      const nextX = cursor.x + ((x - cursor.x) * step) / steps;
      const nextY = cursor.y + ((y - cursor.y) * step) / steps;
      await point(nextX, nextY);
      await shoot();
    }
  }

  async function clickLocator(locator) {
    const point = await centerOf(locator);
    await glide(point.x, point.y);
    await locator.click();
    await page.evaluate(([px, py]) => window.__demoRipple(px, py), [point.x, point.y]);
    await shoot(5);
  }

  async function centerOf(locator) {
    const box = await locator.boundingBox();
    if (!box) throw new Error("找不到要点的位置");
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  }

  function mark(tilt) {
    const at = frame / FRAME_RATE;
    const last = marks.at(-1);
    if (last?.tilt === tilt) return;
    marks.push({ at, tilt });
  }

  async function showMessages(items) {
    await page.evaluate((next) => {
      const app = document.querySelector("#app").__vue_app__;
      const store = app.config.globalProperties.$pinia._s.get("app");
      store.messages.welcome = next;
      const field = document.querySelector(".composer-field");
      if (field) field.replaceChildren();
    }, items);
  }

  try {
    await prepare(page);
    await armCursor(page);
    mark("right");
    const front = page.locator(".tree-workspace").filter({ hasText: "前端" });
    await clickLocator(front.locator(".tree-name", { hasText: /^src$/ }));
    const views = front.locator(".tree-name", { hasText: /^views$/ });
    await views.waitFor({ timeout: 8_000 });
    await clickLocator(views);
    const login = front.locator(".tree-name", { hasText: "LoginView.vue" });
    await login.waitFor({ timeout: 8_000 });
    await clickLocator(login);
    await page.locator(".monaco-editor .view-line").first().waitFor({ timeout: 15_000 });
    await shoot(6);

    const line = page.locator(".monaco-editor .view-line").nth(17);
    const box = await line.boundingBox();
    if (!box) throw new Error("编辑器里没有可选的代码");
    const startX = box.x + 28;
    const startY = box.y + box.height / 2;
    await glide(startX, startY);
    await page.mouse.down();
    await page.mouse.move(startX + 260, startY + box.height * 2, { steps: 8 });
    await page.mouse.up();
    await shoot(3);
    await page.keyboard.press("Control+i");
    await page.locator(".composer-chip").first().waitFor({ timeout: 8_000 });
    await shoot(5);

    mark("left");
    const field = page.locator(`.composer-field[data-placeholder*='${UI.placeholder}']`);
    await clickLocator(field);
    await page.keyboard.type("@");
    const lin = page.locator(".ds-select-option", { hasText: "林澄" });
    await lin.waitFor({ timeout: 8_000 });
    await shoot(6);
    await clickLocator(lin);
    await page.keyboard.insertText(UI.demoType);
    await shoot(6);
    const send = page.locator(".send-button").first();
    const sendPoint = await centerOf(send);
    await glide(sendPoint.x, sendPoint.y);
    await page.evaluate(([px, py]) => window.__demoRipple(px, py), [sendPoint.x, sendPoint.y]);
    await shoot(4);

    const user = demoMessage("demo-user", "user", UI.demoType, null, null);
    const step = (timeline, content) => demoMessage("demo-work", "assistant", content, "lin", "miku", timeline);
    const read = timelineItem(1, "tool_use", { tool: "Read", callId: "read-login", input: { path: "src/views/LoginView.vue" } });
    const edit = timelineItem(2, "tool_use", { tool: "Edit", callId: "edit-login", input: { path: "src/views/LoginView.vue" } });
    await showMessages([user, step([read], "")]);
    await shoot(8);
    await showMessages([user, step([read, edit], "")]);
    await shoot(8);
    await showMessages([
      user,
      step([read, edit], UI.demoDone),
    ]);
    await page.getByText(UI.demoDoneMark).first().waitFor({ timeout: 8_000 });
    await shoot(8);
    const reply = demoMessage("demo-miku", "assistant", UI.demoReply, "miku", "lin");
    await showMessages([
      user,
      step([read, edit], UI.demoDone),
      reply,
    ]);
    const chat = page.getByText(UI.demoReplyMark).first();
    await chat.waitFor({ timeout: 8_000 });
    const chatPoint = await centerOf(chat);
    await glide(chatPoint.x, chatPoint.y);
    await shoot(8);
  } finally {
    await browser.close();
  }

  await writeVideo();
}

function demoMessage(id, role, content, agentId, audienceId, timeline = []) {
  return {
    id,
    sessionId: "welcome",
    role,
    content,
    runId: role === "assistant" ? `run-${id}` : null,
    agentId,
    audienceType: audienceId ? "agent" : null,
    audienceId,
    targetType: "squad",
    targetId: "preview-squad",
    failureReason: null,
    elapsedMs: role === "assistant" ? 12_000 : null,
    messageKind: "message",
    quickActions: [],
    timeline,
    attachments: [],
    createdAt: new Date().toISOString(),
  };
}

function timelineItem(seq, eventType, extra) {
  return {
    seq,
    eventType,
    callId: extra.callId ?? null,
    tool: extra.tool ?? null,
    content: extra.content ?? null,
    input: extra.input ?? null,
    output: extra.output ?? null,
    createdAt: new Date().toISOString(),
  };
}

async function writeVideo() {
  const ffmpegRoot = path.join(process.env.LOCALAPPDATA || "", "ms-playwright");
  const ffmpeg = await findFfmpeg(ffmpegRoot);
  if (!ffmpeg) throw new Error("没有找到 Playwright 的 ffmpeg");
  const frames = (await readdir(FRAMES))
    .filter((name) => name.endsWith(".jpg"))
    .sort()
    .map((name) => path.join(FRAMES, name));
  const output = path.join(OUT, "workbench.webm");
  const duration = frames.length / FRAME_RATE
  const cues = marks.map((mark, index) => ({
    until: marks[index + 1]?.at ?? 999,
    focus: mark.tilt === "left" ? "chat" : "tree",
  }))
  const tail = cues.at(-1)
  if (tail && duration > 1.6) {
    tail.until = Math.max(duration - 1.4, (cues.at(-2)?.until ?? 0) + 0.2)
    cues.push({ until: 999, focus: "full" })
  }
  await writeFile(path.join(OUT, "workbench.cues.json"), `${JSON.stringify(cues, null, 2)}\n`);
  await encode(ffmpeg, frames, output);
  await rm(FRAMES, { recursive: true, force: true });
  console.log(output);
}

let mock = null;
if (process.env.DEMO_ENCODE_ONLY === "1") {
  await writeVideo();
} else {
  if (!(await isServerUp())) mock = await startMock();
  try {
    await capture();
  } finally {
    if (mock && !mock.killed) mock.kill("SIGTERM");
  }
}
