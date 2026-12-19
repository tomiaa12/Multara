const { chromium, webkit, devices } = require("playwright");
const input = require("node:readline").createInterface({
  input: process.stdin,
});
let browser, page, origin;
const events = new Map();
const refs = new Map();
function note(text) {
  const key = String(text).replace(/\d+/g, "#");
  if (events.has(key)) events.get(key).n++;
  else if (events.size < 40) events.set(key, { text: String(text).slice(0, 300), n: 0 });
}
function eventsOut() {
  const out = [...events.values()].map(({ text, n }) => text + (n ? ` (and ${n} more like it)` : ""));
  events.clear();
  return out;
}
function watch(target) {
  target.on("pageerror", (e) => note("page error: " + e.message));
  target.on("console", (m) => {
    if (m.type() === "error") note("console error: " + m.text());
  });
  target.on("response", (r) => {
    if (r.status() >= 400) note("HTTP " + r.status() + " " + r.url());
  });
  target.on("requestfailed", (req) => {
    const fail = req.failure()?.errorText || "";
    if (/cancel|abort/i.test(fail)) return;
    note("request failed (" + fail + "): " + req.url());
  });
}
const editable = 'textarea,input:not([type=hidden],[type=checkbox],[type=radio],[type=submit],[type=button],[type=file]),[contenteditable=true]';
async function snapshot() {
  await Promise.all([...refs.values()].map(h => h.dispose().catch(() => {})));
  refs.clear();
  const rows = [];
  for (const frame of page.frames()) {
    if (frame.url() !== "about:blank" && new URL(frame.url()).origin !== origin) continue;
    const handles = await frame.locator(`${editable},button,a[href],input[type=checkbox],input[type=radio],input[type=submit],[role=button],[role=checkbox],select`).filter({visible:true}).elementHandles();
    for (const h of handles) {
      if (refs.size >= 100) { await h.dispose(); continue; }
      const box = await h.boundingBox();
      if (!box) { await h.dispose(); continue; }
      const [kind, label, state] = await h.evaluate((el, selector) => {
        const field = el.matches(selector);
        const name = el.getAttribute("aria-label") || el.labels?.[0]?.innerText ||
          el.getAttribute("placeholder") || el.innerText || el.name || el.id || el.type || "";
        const state = el.disabled ? "disabled" : field ? (el.value || el.innerText ? "filled" : "empty")
          : el.matches("[type=checkbox],[type=radio]") ? (el.checked ? "checked" : "unchecked") : "";
        return [field ? "field" : "button",name.trim().replace(/\s+/g," ").slice(0,100),state];
      },editable);
      const ref = "@e" + (refs.size+1);
      refs.set(ref,h);
      rows.push(`- ${ref} ${kind} ${JSON.stringify(label)} centre=(${Math.round(box.x+box.width/2)},${Math.round(box.y+box.height/2)}) ${state}`);
    }
  }
  const {width,height} = page.viewportSize();
  return [`Viewport ${width}x${height} CSS px`,...rows,await page.locator("body").ariaSnapshot()].join("\n").slice(0,30000);
}

async function resolveControl(name, field) {
  if (/^@e\d+$/.test(name)) {
    const handle = refs.get(name);
    if (!handle || !await handle.isVisible()) throw Error("Stale reference. Run snapshot again.");
    return handle;
  }
  const exact = {exact:true};
  let candidates = page.getByLabel(name,exact).or(page.getByPlaceholder(name,exact))
    .or(page.getByRole("textbox",{name,exact:true})).or(page.getByRole("spinbutton",{name,exact:true}));
  if (field) candidates = candidates.and(page.locator(editable));
  else candidates = candidates.or(page.getByText(name,exact)).or(page.getByRole("button",{name,exact:true}));
  const visible = candidates.filter({visible:true});
  const count = await visible.count();
  if (count !== 1) throw Error(`Matched ${count} controls. Run snapshot and use @eN, or tap then type.`);
  return visible;
}
async function act({
  op,
  value,
  persona,
  engine,
  width,
  videoDir,
  blocks,
  offline,
}) {
  let point;
  if (op === "open") {
    origin = new URL(value).origin;
    const preset = devices[persona?.device.emulate] || {};
    const driver =
      (engine || preset.defaultBrowserType) === "webkit" ? webkit : chromium;
    browser = await driver.launch({
      ...(driver === chromium &&
      process.platform === "win32" &&
      !require("node:fs").existsSync(chromium.executablePath())
        ? { channel: "msedge" }
        : {}),
    });
    page = await browser.newPage({
      ...preset,
      deviceScaleFactor: preset.deviceScaleFactor || 1,
      locale: persona?.locale,
      colorScheme: persona?.device.theme || "light",
      reducedMotion: persona?.device.reduce_motion ? "reduce" : "no-preference",
      ...(width ? { viewport: { width, height: 850 } } : {}),
      serviceWorkers: "block",
      ...(videoDir ? { recordVideo: { dir: videoDir } } : {}),
    });
    page.setDefaultTimeout(8000);
    await page.context().route("**/*", (route) => {
      const req = route.request();
      const host = new URL(req.url()).hostname;
      if (
        blocks?.some((domain) => host === domain || host.endsWith("." + domain))
      ) {
        if (req.isNavigationRequest())
          note("link to a blocked host, not loaded: " + req.url());
        return route.abort();
      }
      return req.isNavigationRequest() && new URL(req.url()).origin !== origin
        ? route.abort()
        : route.continue();
    });
    watch(page);
    try {
      await page.goto(value, {
        waitUntil: "domcontentloaded",
        timeout: 30000,
      });
    } catch (e) {
      note("the start page did not load: " + String(e.message || e).split("\n")[0].slice(0, 200));
    }
    if (offline) await page.context().setOffline(true);
  } else if (op === "click") {
    const locator = await resolveControl(value,false);
    await locator.scrollIntoViewIfNeeded();
    const b = await locator.boundingBox();
    const size = page.viewportSize();
    if (b && size)
      point = [
        (b.x + b.width / 2) / size.width,
        (b.y + b.height / 2) / size.height,
      ];
    await locator.click();
  } else if (op === "fill") {
    const split = value.indexOf("=");
    if (split <= 0) throw Error("Expected @eN=text or label=text");
    const target = await resolveControl(value.slice(0,split),true);
    const text = value.slice(split+1);
    await target.fill(text);
    if (!await target.evaluate(el=>!!(el.value || el.innerText)) && text)
      throw Error("Field is still empty. Inspect snapshot before retrying.");
  } else if (op === "tap") {
    const [x,y] = value.trim().split(/\s+/).map(Number);
    const {width,height} = page.viewportSize();
    if (!(x>=0 && x<width && y>=0 && y<height)) throw Error("Tap outside viewport");
    point = [x/width,y/height];
    if (await page.evaluate(()=>navigator.maxTouchPoints>0)) await page.touchscreen.tap(x,y);
    else await page.mouse.click(x,y);
  } else if (op === "type") {
    const focus = page.locator(":focus").and(page.locator(editable));
    if (await focus.count() !== 1 || !await focus.isEditable()) throw Error("Tap an editable field first");
    await focus.selectText();
    await page.keyboard.insertText(value);
  } else if (op === "enter") {
    await page.keyboard.press("Enter");
  } else if (op === "back") await page.goBack();
  else if (op === "scroll") await page.mouse.wheel(0, value==="up"?-600:600);
  else if (op !== "snapshot") throw Error("Unknown action");
  await page.waitForTimeout(350);
  const scroll = await page.evaluate(() => {
    const el = document.scrollingElement || document.documentElement;
    return {
      scroll: Math.round(el.scrollTop),
      max: Math.max(0, Math.round(el.scrollHeight - el.clientHeight)),
    };
  }).catch(() => ({ scroll: 0, max: 0 }));
  return {
    point,
    video: await page.video()?.path(),
    tree: await snapshot(),
    width: page.viewportSize().width,
    height: page.viewportSize().height,
    image: (await page.screenshot({scale:"css"})).toString("base64"),
    url: page.url(),
    title: await page.title().catch(() => ""),
    scroll: scroll.scroll,
    max: scroll.max,
    logs: eventsOut(),
  };
}
(async () => {
  try {
    for await (const line of input) {
      try {
        console.log(JSON.stringify(await act(JSON.parse(line))));
      } catch (e) {
        console.log(JSON.stringify({ error: e.message }));
      }
    }
  } finally {
    await page?.context().close();
    await browser?.close();
  }
})();
