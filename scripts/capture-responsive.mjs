/**
 * 响应式视口矩阵截图（docs/响应式布局.md 3.2）：视口 × 亮暗主题 × 语言 × 页面。
 * 用法：pnpm dev:web 起好后 `node scripts/capture-responsive.mjs`；未起服务时自动拉起 `pnpm dev:web`。
 * 环境变量：
 *   MULTARA_URL              默认 http://127.0.0.1:1420
 *   MULTARA_RESPONSIVE_OUT   输出目录，默认 screenshots/responsive
 *   MULTARA_LOCALES          逗号分隔，默认 zh-CN
 *   MULTARA_THEMES           逗号分隔，默认 light,dark
 *   MULTARA_PAGES            逗号分隔的页面 id，默认全部
 *   MULTARA_VIEWPORTS        逗号分隔的视口 id，默认全部
 */
import { chromium, devices } from "playwright";
import { mkdir } from "node:fs/promises";
import path from "node:path";
import { spawn } from "node:child_process";

// 开发服务器默认只监听 127.0.0.1，localhost 在部分系统上先解析到 ::1
const BASE = process.env.MULTARA_URL || "http://127.0.0.1:1420";
const OUT = path.resolve(process.env.MULTARA_RESPONSIVE_OUT || "screenshots/responsive");
const CHANNEL = process.env.PLAYWRIGHT_CHANNEL || "chrome";
const SERVER_TIMEOUT_MS = 60000;
const SETTLE_MS = 600;

const list = (value, fallback) => (value ? value.split(",").map((item) => item.trim()).filter(Boolean) : fallback);

const LOCALES = list(process.env.MULTARA_LOCALES, ["zh-CN"]);
const THEMES = list(process.env.MULTARA_THEMES, ["light", "dark"]);

/** device 只借用 UA / 触屏 / 像素比，视口以 3.2 矩阵为准 */
const VIEWPORTS = [
  { id: "phone-360x780", width: 360, height: 780, device: "Galaxy S9+" },
  { id: "iphone-390x844", width: 390, height: 844, device: "iPhone 15" },
  { id: "iphone-393x852", width: 393, height: 852, device: "iPhone 15 Pro" },
  { id: "android-412x915", width: 412, height: 915, device: "Pixel 7" },
  { id: "phone-landscape-844x390", width: 844, height: 390, device: "iPhone 15" },
  { id: "fold-cover-344x882", width: 344, height: 882, device: "Galaxy S9+" },
  { id: "fold-open-673x841", width: 673, height: 841, device: "Galaxy Tab S4" },
  { id: "fold-open-841x673", width: 841, height: 673, device: "Galaxy Tab S4" },
  { id: "pixel-fold-840x701", width: 840, height: 701, device: "Galaxy Tab S4" },
  { id: "ipad-mini-744x1133", width: 744, height: 1133, device: "iPad Mini" },
  { id: "ipad-820x1180", width: 820, height: 1180, device: "iPad (gen 7)" },
  { id: "ipad-1180x820", width: 1180, height: 820, device: "iPad (gen 7)" },
  { id: "ipad-pro-1024x1366", width: 1024, height: 1366, device: "iPad Pro 11" },
  { id: "ipad-pro-1366x1024", width: 1366, height: 1024, device: "iPad Pro 11" },
  { id: "desktop-900x620", width: 900, height: 620 },
  { id: "desktop-1360x860", width: 1360, height: 860 },
  { id: "desktop-1920x1080", width: 1920, height: 1080 },
].filter((item) => list(process.env.MULTARA_VIEWPORTS, null)?.includes(item.id) ?? true);

const PAGES = [
  { id: "projects", hash: "#/projects" },
  { id: "workbench", hash: "#/projects/preview-project" },
  { id: "inbox", hash: "#/inbox" },
  { id: "tasks", hash: "#/tasks" },
  { id: "task-detail", hash: "#/tasks/task-1" },
  { id: "agents", hash: "#/agents" },
  { id: "remote", hash: "#/remote" },
  { id: "preview", hash: "#/preview" },
].filter((item) => list(process.env.MULTARA_PAGES, null)?.includes(item.id) ?? true);

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function isServerUp() {
  try {
    return (await fetch(BASE)).ok;
  } catch {
    return false;
  }
}

async function startDevServer() {
  const child = spawn("pnpm", ["dev:web"], { cwd: path.resolve("."), stdio: "ignore", shell: true, env: process.env });
  const started = Date.now();
  while (Date.now() - started < SERVER_TIMEOUT_MS) {
    if (await isServerUp()) return child;
    await sleep(400);
  }
  child.kill();
  throw new Error(`Timed out waiting for ${BASE}`);
}

function contextOptions(viewport, theme) {
  const descriptor = viewport.device ? devices[viewport.device] : undefined;
  return {
    ...(descriptor ?? { deviceScaleFactor: 1 }),
    viewport: { width: viewport.width, height: viewport.height },
    screen: { width: viewport.width, height: viewport.height },
    colorScheme: theme,
  };
}

async function applySettings(page, locale, theme) {
  await page.evaluate(
    async ({ language, theme: nextTheme }) => {
      const app = document.querySelector("#app")?.__vue_app__;
      const store = app?.config?.globalProperties?.$pinia?._s?.get("app");
      if (!store?.saveSettings) throw new Error("app store missing");
      await store.saveSettings({ language, theme: nextTheme });
      // 预览数据下 saveSettings 不会重新应用主题，直接写（同 theme.ts 的 applyThemeSetting）
      document.documentElement.dataset.theme = nextTheme;
      localStorage.setItem("multara.theme", nextTheme);
    },
    { language: locale, theme },
  );
  await page.waitForTimeout(SETTLE_MS);
}

async function openHash(page, hash) {
  await page.evaluate((next) => {
    location.hash = next;
  }, hash);
  await page.waitForTimeout(SETTLE_MS);
}

async function captureContext(browser, viewport, theme) {
  const context = await browser.newContext(contextOptions(viewport, theme));
  try {
    const page = await context.newPage();
    await page.goto(`${BASE}/#/projects`, { waitUntil: "domcontentloaded" });
    // pnpm dev:web 先探测开发桥，超时后才回落到预览数据
    await page.waitForFunction(
      () => {
        const store = document.querySelector("#app")?.__vue_app__?.config?.globalProperties?.$pinia?._s?.get("app");
        return Boolean(store && !store.loading && store.data);
      },
      null,
      { timeout: SERVER_TIMEOUT_MS },
    );
    await page.waitForTimeout(SETTLE_MS);
    const files = [];
    for (const locale of LOCALES) {
      await applySettings(page, locale, theme);
      const dir = path.join(OUT, locale, theme, viewport.id);
      await mkdir(dir, { recursive: true });
      for (const entry of PAGES) {
        await openHash(page, entry.hash);
        const file = path.join(dir, `${entry.id}.png`);
        await page.screenshot({ path: file });
        files.push(file);
      }
    }
    return files;
  } finally {
    await context.close();
  }
}

/** 开发服务器热更新会整页刷新，打断本组截图；整组重来 */
const ATTEMPTS = 3;

async function capture() {
  const browser = await chromium.launch({ headless: true, channel: CHANNEL });
  let count = 0;
  for (const viewport of VIEWPORTS) {
    for (const theme of THEMES) {
      for (let attempt = 1; attempt <= ATTEMPTS; attempt += 1) {
        try {
          const files = await captureContext(browser, viewport, theme);
          files.forEach((file) => console.log(file));
          count += files.length;
          break;
        } catch (error) {
          console.warn(`retry ${viewport.id}/${theme} (${attempt}/${ATTEMPTS}): ${error?.message ?? error}`);
          if (attempt === ATTEMPTS) throw error;
        }
      }
    }
  }
  await browser.close();
  console.log(`Done: ${count} screenshots under ${OUT}`);
}

async function main() {
  const child = (await isServerUp()) ? null : await startDevServer();
  try {
    await capture();
  } finally {
    child?.kill();
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
