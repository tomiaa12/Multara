import { chromium } from "playwright";
import { mkdir } from "node:fs/promises";
import path from "node:path";
import { spawn } from "node:child_process";
import { docsLocale, docsOut, docsUi } from "./docs-locale.mjs";

const PORT = process.env.MULTARA_MOCK_PORT || "1422";
const BASE = `http://127.0.0.1:${PORT}`;
const OUT = docsOut();
const LOCALE = docsLocale();
const UI = docsUi();
const VIEWPORT = { width: 1600, height: 1000 };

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
  }, LOCALE);
  await page.waitForTimeout(400);
}

async function shot(page, file) {
  await page.screenshot({ path: path.join(OUT, file) });
  console.log(file);
}

async function capture() {
  await mkdir(OUT, { recursive: true });
  const browser = await chromium.launch({ headless: true, channel: "chrome" });
  const page = await browser.newPage({ viewport: VIEWPORT, deviceScaleFactor: 1, colorScheme: "dark" });
  await prepare(page);

  await page.goto(`${BASE}/#/projects`, { waitUntil: "domcontentloaded" });
  await page.getByText("登录改造").first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot(page, "projects.png");

  await page.getByRole("tab", { name: UI.chatMode, exact: true }).click();
  await page.locator(".req-run-rail").waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot(page, "projects-chat.png");

  await page.goto(`${BASE}/#/runtimes`, { waitUntil: "domcontentloaded" });
  await page.getByText("Claude Code").first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot(page, "runtimes.png");

  await page.goto(`${BASE}/#/projects/req-login`, { waitUntil: "domcontentloaded" });
  await page.locator(".tree-name", { hasText: /^src$/ }).first().click({ timeout: 20_000 });
  await page.locator(".tree-name", { hasText: /^views$/ }).first().click();
  await page.locator(".tree-name", { hasText: "LoginView.vue" }).click();
  await page.locator(".monaco-editor").first().waitFor({ timeout: 20_000 });
  await page.getByText("页面改好了").waitFor({ timeout: 15_000 });
  await page.waitForTimeout(600);
  await page.locator(".workbench").screenshot({ path: path.join(OUT, "workbench.png") });
  console.log("workbench.png");

  await page.locator(".editor-add-tab").first().click();
  await page.locator(".device-catalog").waitFor({ timeout: 15_000 });
  await page.getByText("iPhone 17", { exact: true }).waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await page.locator(".workbench").screenshot({ path: path.join(OUT, "device-page.png") });
  console.log("device-page.png");
  await page.locator(".device-sources h3 button").click();
  await page.locator(".domain-modal").waitFor({ timeout: 8_000 });
  await page.waitForTimeout(300);
  await shot(page, "device-source.png");
  await page.keyboard.press("Escape");
  await page.locator(".domain-modal").waitFor({ state: "detached", timeout: 5_000 }).catch(() => {});

  await page.goto(`${BASE}/#/agents`, { waitUntil: "domcontentloaded" });
  await page.getByText("林澄", { exact: true }).waitFor({ timeout: 15_000 });
  await page.waitForTimeout(500);
  await shot(page, "agents.png");

  await page.goto(`${BASE}/#/tasks`, { waitUntil: "domcontentloaded" });
  await page.getByText("登录过期后回到原来的页面", { exact: true }).waitFor({ timeout: 15_000 });
  await page.waitForTimeout(500);
  await shot(page, "tasks.png");

  await page.goto(`${BASE}/#/squads/preview-squad`, { waitUntil: "domcontentloaded" });
  await page.getByText("产品开发小队", { exact: true }).waitFor({ timeout: 15_000 });
  await page.waitForTimeout(500);
  await shot(page, "squad.png");

  await browser.close();
}

const alreadyUp = await isServerUp();
let child = null;
if (!alreadyUp) child = await startMock();
try {
  await capture();
} finally {
  if (child && !child.killed) child.kill("SIGTERM");
}
