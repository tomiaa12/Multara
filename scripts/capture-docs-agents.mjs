import { chromium } from "playwright";
import { mkdir, readFile, readdir, rm } from "node:fs/promises";
import path from "node:path";
import { spawn } from "node:child_process";
import { docsLocale, docsOut, docsUi } from "./docs-locale.mjs";

const PORT = process.env.MULTARA_MOCK_PORT || "1422";
const BASE = `http://127.0.0.1:${PORT}`;
const OUT = docsOut();
const UI = docsUi();
const FRAMES = path.join(OUT, ".agent-frames");
const FRAME_RATE = 12;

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
      "-analyzeduration", "10000000",
      "-probesize", "5000000",
      "-framerate", String(FRAME_RATE),
      "-f", "image2pipe",
      "-c:v", "mjpeg",
      "-i", "pipe:0",
      "-vf", "scale=iw:-2",
      "-c:v", "libvpx-vp9",
      "-crf", "18",
      "-b:v", "0",
      "-pix_fmt", "yuv420p",
      "-deadline", "good",
      "-cpu-used", "2",
      output,
    ], { stdio: ["pipe", "inherit", "inherit"] });
    child.stdin.on("error", () => {});
    child.on("error", reject);
    child.on("exit", (code) => {
      if (code === 0) resolve();
      else reject(new Error(`ffmpeg 退出 ${code}`));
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

async function capture() {
  await rm(FRAMES, { recursive: true, force: true });
  await mkdir(FRAMES, { recursive: true });
  const browser = await chromium.launch({ headless: true, channel: "chrome" });
  const page = await browser.newPage({
    viewport: { width: 1600, height: 1000 },
    deviceScaleFactor: 1,
    colorScheme: "dark",
  });
  let frame = 0;

  async function shoot(count = 1) {
    for (let index = 0; index < count; index += 1) {
      frame += 1;
      const name = String(frame).padStart(4, "0");
      await page.screenshot({ path: path.join(FRAMES, `frame-${name}.jpg`), type: "jpeg", quality: 90 });
    }
  }

  async function point(x, y) {
    await page.mouse.move(x, y);
    await page.evaluate(([px, py]) => window.__demoCursor?.(px, py), [x, y]);
  }

  async function centerOf(locator) {
    const box = await locator.boundingBox();
    if (!box) throw new Error("找不到要点的位置");
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  }

  try {
    await page.goto(`${BASE}/#/agents`, { waitUntil: "domcontentloaded" });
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
    await page.locator(".agent-avatar img").nth(6).waitFor({ timeout: 15_000 });
    await page.waitForTimeout(400);
    await page.screenshot({ path: path.join(OUT, "agents.png") });
    console.log("agents.png");

    await page.evaluate(() => {
      const style = document.createElement("style");
      style.textContent = `
        #demo-cursor {
          position: fixed;
          z-index: 80;
          width: 16px;
          height: 16px;
          border-radius: 50%;
          background: #fff;
          box-shadow: 0 0 0 7px rgb(62 207 142 / 40%);
          pointer-events: none;
          transform: translate(-50%, -50%);
        }
      `;
      document.head.appendChild(style);
      const cursor = document.createElement("div");
      cursor.id = "demo-cursor";
      document.body.appendChild(cursor);
      window.__demoCursor = (x, y) => {
        cursor.style.left = `${x}px`;
        cursor.style.top = `${y}px`;
      };
    });

    await shoot(8);
    const fab = page.locator(".chat-fab");
    const fabPoint = await centerOf(fab);
    await point(fabPoint.x, fabPoint.y);
    await shoot(4);
    await fab.click();
    await page.locator(".floating-chat.open .composer-field").waitFor({ timeout: 8_000 });
    await shoot(6);

    const field = page.locator(".floating-chat.open .composer-field");
    const fieldPoint = await centerOf(field);
    await point(fieldPoint.x, fieldPoint.y);
    await field.click();
    for (const chunk of UI.promptChunks) {
      await page.keyboard.insertText(chunk);
      await shoot(3);
    }

    const send = page.locator(".floating-chat .send-button");
    const sendPoint = await centerOf(send);
    await point(sendPoint.x, sendPoint.y);
    await shoot(3);
    await send.click();
    await page.getByText("本地调度队列").waitFor({ timeout: 8_000 });
    await page.evaluate(({ prompt, reply, agentDesc }) => {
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
      const source = store.data.agents.find((item) => item.id === "lin");
      if (source && !store.data.agents.some((item) => item.id === "linxia")) {
        store.data.agents.push({
          id: "linxia",
          name: "林夏",
          avatar: "/avatars/front.svg",
          description: agentDesc,
          instructions: agentDesc,
          runtimeId: "claude",
          model: source.model || "auto",
          maxConcurrentTasks: source.maxConcurrentTasks,
          skillIds: ["figma-to-code"],
          mcpIds: [],
          systemKey: null,
          systemInstructions: null,
        });
      }
    }, { prompt: UI.prompt, reply: UI.reply, agentDesc: UI.agentDesc });
    await page.getByText(UI.replyMark).waitFor({ timeout: 8_000 });
    await page.getByText("林夏", { exact: true }).waitFor({ timeout: 8_000 });
    await shoot(30);
  } finally {
    await browser.close();
  }

  const ffmpegRoot = path.join(process.env.LOCALAPPDATA || "", "ms-playwright");
  const ffmpeg = await findFfmpeg(ffmpegRoot);
  if (!ffmpeg) throw new Error("没有找到 Playwright 的 ffmpeg");
  const frames = (await readdir(FRAMES))
    .filter((name) => name.endsWith(".jpg"))
    .sort()
    .map((name) => path.join(FRAMES, name));
  const output = path.join(OUT, "agents.webm");
  await encode(ffmpeg, frames, output);
  await rm(FRAMES, { recursive: true, force: true });
  console.log(output);
}

let mock = null;
if (!(await isServerUp())) mock = await startMock();
try {
  await capture();
} finally {
  if (mock && !mock.killed) mock.kill("SIGTERM");
}
