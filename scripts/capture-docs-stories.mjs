import { chromium } from "playwright";
import { mkdir } from "node:fs/promises";
import path from "node:path";
import { docsLocale, docsOut, docsUi } from "./docs-locale.mjs";

const BASE = "http://127.0.0.1:1422";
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

  await page.goto(`${BASE}/#/mcp`, { waitUntil: "domcontentloaded" });
  await page.getByText("browser").first().waitFor({ timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot(page, "mcp.png");

  await page.goto(`${BASE}/#/channels`, { waitUntil: "domcontentloaded" });
  await page.getByRole("button", { name: UI.addChannel }).click();
  await page.getByText(UI.channelBrand).first().waitFor({ timeout: 10_000 });
  await page.waitForTimeout(300);
  await shot(page, "channels.png");
  await page.keyboard.press("Escape");
  await page.locator(".modal-backdrop").waitFor({ state: "detached", timeout: 5_000 }).catch(() => {});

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
