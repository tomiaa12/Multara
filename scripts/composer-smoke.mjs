// Run with MULTARA_MOCK_PORT=1457 pnpm dev:mock. Uses only the showcase conversation.
import assert from "node:assert/strict";
import { chromium, webkit } from "playwright";

for (const engine of [chromium, webkit]) {
  const browser = await engine.launch();
  try {
    const page = await browser.newPage({ locale: "zh-CN" });
    page.setDefaultTimeout(5000);
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.addInitScript(() => performance.setResourceTimingBufferSize(5000));
    await page.goto("http://127.0.0.1:1457");
    await page.getByText("收件箱", { exact: true }).first().click();
    await page.getByText("登录过期后回到原来的页面", { exact: true }).first().click();
    const field = page.locator('.composer-field[contenteditable="true"]:visible').last();
    await field.click();
    const menu = page.locator(".composer-suggest-menu:visible");
    const key = k => page.keyboard.press(k);
    const type = s => page.keyboard.insertText(s);
    const text = () => field.evaluate(el => el.textContent.replaceAll("\u00a0", " ").replaceAll("\u200b", ""));
    const chips = field.locator(".composer-chip");
    const replace = async s => { await key("Meta+a"); await type(s); };
    const transfer = (event, format = "", data = "") => field.evaluate((el, [event, format, data]) => {
      const dt = new DataTransfer();
      if (format) dt.setData(format, data);
      const rect = el.getBoundingClientRect();
      const init = { bubbles: true, cancelable: true, clientX: rect.right - 5, clientY: rect.top + 8 };
      const e = event === "drop" ? new DragEvent(event, { ...init, dataTransfer: dt })
        : new ClipboardEvent(event, { ...init, clipboardData: dt });
      el.dispatchEvent(e);
      return [e.defaultPrevented, dt.getData("text/html"), dt.getData("text/plain")];
    }, [event, format, data]);
    await type("前 后");
    await key("ArrowLeft");
    await type("@");
    await menu.waitFor();
    await key("ArrowDown");
    await key("ArrowUp");
    await key("ArrowLeft");
    await key("ArrowRight");
    await menu.getByText("Miku", { exact: true }).click();
    assert.equal(await chips.count(), 1);
    await type("中");
    assert((await text()).endsWith("中后"), await text());
    await key("Meta+z");
    await key("Meta+z");
    assert.equal(await text(), "前 @后");
    await key("Escape");
    await menu.waitFor({ state: "hidden" });
    await replace("abc");
    await transfer("paste", "text/plain", "DEF");
    assert.equal(await text(), "abcDEF");
    await key("Meta+z");
    assert.equal(await text(), "abc");
    await transfer("paste", "text/plain", "https://example.org");
    assert.equal(await chips.count(), 1);
    await key("Meta+z");
    assert.equal(await text(), "abc");
    await key("Meta+Shift+z");
    assert.equal(await chips.count(), 1);
    await key("Meta+a");
    const [cut, html] = await transfer("cut");
    assert(cut && html);
    assert.equal(await text(), "");
    await transfer("paste", "text/html", html);
    assert.equal(await text(), "abcexample.org ");
    await key("Meta+z");
    assert.equal(await text(), "");
    await key("Meta+z");
    assert.equal(await text(), "abcexample.org ");
    await replace("a");
    await key("Shift+Enter");
    await type("b");
    await key("ArrowUp");
    await key("ArrowDown");
    await key("Meta+z");
    assert.equal(await text(), "a");
    await key("Meta+z");
    assert.equal(await field.locator("br").count(), 0);
    await replace("q");
    await transfer("paste", "text/plain", "one\ntwo\nthree");
    assert.equal(await chips.count(), 1);
    await key("Meta+a");
    const [copied, rich, plain] = await transfer("copy");
    assert(copied && rich);
    assert.equal(plain.trim(), "qone\ntwo\nthree");
    await transfer("paste", "text/html", rich);
    assert.equal(await chips.count(), 1);
    await replace("#");
    await menu.waitFor();
    await key("Escape");
    await replace("/");
    await menu.waitFor();
    await menu.getByText("browser-test", { exact: true }).click();
    assert.equal(await chips.count(), 1);
    await key("Meta+z");
    assert.equal(await text(), "/");
    await menu.waitFor();
    await key("Shift+ArrowLeft");
    await menu.waitFor({ state: "hidden" });
    await type("ok");
    assert.equal(await text(), "ok");
    for (const [mime, data] of [
      ["application/x-multara-workspace-file", JSON.stringify({ workspaceId: "demo", path: "internal.ts", isDirectory: false })],
      ["text/uri-list", "file:///tmp/external.txt"],
    ]) {
      const [handled] = await transfer("drop", mime, data);
      assert(handled, mime);
      const name = mime === "text/uri-list" ? "external.txt" : "internal.ts";
      await chips.filter({ hasText: name }).waitFor();
      assert((await text()).includes(name), await text());
      await key("Meta+z");
      assert(!(await text()).includes(name));
      await key("Meta+Shift+z");
      assert((await text()).includes(name));
    }
    await page.evaluate(async () => {
      const url = performance.getEntriesByType("resource").find(r => r.name.includes("/src/components/chat/workspace-file-drag.ts"))?.name;
      const { beginWorkspaceFilePointerDrag } = await import(url ?? "/src/components/chat/workspace-file-drag.ts");
      const source = document.createElement("button");
      source.id = "drag-fixture";
      source.style.cssText = "position:fixed;left:60px;top:80px;z-index:99999";
      source.textContent = "test.ts";
      source.onpointerdown = e => beginWorkspaceFilePointerDrag(e, { workspaceId: "demo", path: "test.ts" }, {
        onMove: (_, zone) => { source.dataset.move = zone; },
        onDrop: (_, zone) => { source.dataset.zone = zone; },
      });
      document.body.append(source);
    });
    const source = page.locator("#drag-fixture");
    await source.hover();
    await page.mouse.down();
    await field.hover({ position: { x: 4, y: 8 } });
    assert.equal(await source.getAttribute("data-move"), "composer");
    assert.equal(await page.locator(".chat-composer.is-drop-over").count(), 1);
    await page.mouse.up();
    assert.equal(await source.getAttribute("data-zone"), "composer");
    assert.equal(await page.locator(".chat-composer.is-drop-over").count(), 0);
    await replace("长链接 ");
    await transfer("paste", "text/plain", "https://example.org/" + "a".repeat(200));
    assert(await field.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    await field.evaluate(el => { el.style.maxWidth = "130px"; });
    assert(await field.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
    if (process.env.COMPOSER_SCREENSHOTS) await field.screenshot({ path: "composer-" + engine.name() + ".png" });
    await key("Backspace");
    assert.equal(await chips.count(), 0);
    await key("Meta+z");
    assert.equal(await chips.count(), 1);
    assert.deepEqual(errors, []);
    console.log(engine.name(), "passed");
  } finally {
    await browser.close();
  }
}
