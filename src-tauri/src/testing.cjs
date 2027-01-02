const { chromium, webkit, devices } = require("playwright");
const input = require("node:readline").createInterface({
  input: process.stdin,
});
let browser, page, origin, blockedHosts = [], engineName = "chromium", pages = [];
const events = new Map();
const refs = new Map();
const fs = require("node:fs/promises");
const path = require("node:path");
const captureDir = process.env.MULTARA_CAPTURE_DIR;
let captureIndex = 0;
let latestCapture;

// Each browser process belongs to a single run. Publish the PNG last so
// the UI never imports a partly written screenshot or misses its tree.
async function captureStep(tree, click) {
  const image = await page.screenshot({ scale: "css" });
  const stem = String(++captureIndex).padStart(2, "0");
  const base = path.join(captureDir, stem);
  await fs.writeFile(base + ".tree", tree, { flag: "wx" });
  if (click) await fs.writeFile(base + ".click.json", JSON.stringify(click), { flag: "wx" });
  await fs.writeFile(base + ".tmp", image, { flag: "wx" });
  await fs.rename(base + ".tmp", base + ".png");
  latestCapture = stem + ".png";
  return latestCapture;
}
function hostBlocked(url) {
  let host = "";
  try {
    host = new URL(url).hostname.toLowerCase().replace(/\.$/, "");
  } catch {
    return false;
  }
  return blockedHosts.some((item) => {
    const domain = String(item).toLowerCase().replace(/\.$/, "");
    return domain && (host === domain || host.endsWith("." + domain));
  });
}
function blockedUrl(url) {
  return hostBlocked(typeof url === "string" ? url : url.href);
}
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
    if (hostBlocked(req.url()) || /cancel|abort/i.test(fail)) return;
    note("request failed (" + fail + "): " + req.url());
  });
}
const editable = 'textarea,input:not([type=hidden],[type=checkbox],[type=radio],[type=submit],[type=button],[type=file]),[contenteditable=true]';
function a11yCheck(elements, w, h) {
  const noname = [], small = [];
  for (const e of elements) {
    if (e.kind !== "button" && e.kind !== "field") continue;
    const cx = Math.round(e.x + e.w / 2), cy = Math.round(e.y + e.h / 2);
    if (!e.name && e.w * e.h <= 0.4 * w * h) noname.push([cx, cy]);
    const wd = Math.round(e.w), hd = Math.round(e.h);
    const cut = e.y <= 0 || e.y + e.h >= h || e.x <= 0 || e.x + e.w >= w;
    if (Math.min(wd, hd) < 24 && !e.inline && !cut) small.push([e.name.slice(0, 30), wd, hd, cx, cy]);
  }
  const parts = [];
  if (noname.length) {
    const at = noname.slice(0, 4).map(([x, y]) => `(${x},${y})`).join(" ");
    const more = noname.length > 4 ? ` and ${noname.length - 4} more` : "";
    parts.push(`${noname.length} control${noname.length > 1 ? "s" : ""} with no name at ${at}${more}`);
  }
  if (small.length) {
    const at = small.slice(0, 4).map(([n, wd, hd, x, y]) => `${n ? `"${n}" ` : ""}${wd}x${hd} px at (${x},${y})`).join(", ");
    const more = small.length > 4 ? ` and ${small.length - 4} more` : "";
    parts.push(`${small.length} touch target${small.length > 1 ? "s" : ""} under 24 px: ${at}${more}`);
  }
  return parts.length ? "accessibility check (confirm on the screenshot): " + parts.join("; ") : "";
}
const VIEW = `const vv = window.visualViewport;
  const S = vv ? vv.scale : 1, ox = vv ? vv.offsetLeft : 0, oy = vv ? vv.offsetTop : 0;
  const v = {w: Math.round((vv ? vv.width : innerWidth) * S), h: Math.round((vv ? vv.height : innerHeight) * S),
             toPage: (x, y) => [x / S + ox, y / S + oy],
             box: r => ({x: (r.left - ox) * S, y: (r.top - oy) * S, w: r.width * S, h: r.height * S})};`;
const ELEMENTS_JS = `() => {
  ${VIEW}
  const CONTROL = 'a[href],button,input:not([type=hidden]),select,textarea,summary,label,[role=button],[role=link],' +
    '[role=checkbox],[role=radio],[role=tab],[role=switch],[role=menuitem],[role=slider],[contenteditable=""],[contenteditable=true]';
  const TEXT = 'h1,h2,h3,h4,h5,h6,p,li,td,th,dt,dd,figcaption,blockquote,legend,img[alt]';
  const BUTTON_INPUT = /^(button|submit|reset)$/;
  const clean = s => (s || '').replace(/\\s+/g, ' ').trim();
  const nameOf = el => {
    const by = el.getAttribute('aria-labelledby');
    if (by) {
      const t = clean(by.split(/\\s+/).map(id => document.getElementById(id)).filter(Boolean).map(n => n.textContent).join(' '));
      if (t) return t;
    }
    const own = clean(el.getAttribute('aria-label') || el.getAttribute('alt'));
    if (own) return own;
    if (el.tagName === 'INPUT' && BUTTON_INPUT.test(el.type)) return clean(el.value) || (el.type === 'submit' ? 'Submit' : '');
    if (el.labels && el.labels.length) return clean(el.labels[0].innerText);
    if (!/^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName)) {
      const t = clean(el.innerText);
      if (t) return t;
      const inner = el.querySelector('img[alt],[aria-label]');
      if (inner) return clean(inner.getAttribute('alt') || inner.getAttribute('aria-label'));
    }
    return clean(el.getAttribute('title') || el.getAttribute('placeholder'));
  };
  const onTop = el => {
    const b = v.box(el.getBoundingClientRect());
    const cx = b.x + b.w / 2, cy = b.y + b.h / 2;
    if (b.w < 2 || b.h < 2 || cx < 0 || cy < 0 || cx > v.w || cy > v.h) return null;
    const s = getComputedStyle(el);
    if (s.visibility === 'hidden' || Number(s.opacity) === 0) return null;
    const top = document.elementFromPoint(...v.toPage(cx, cy));
    if (!top) return null;
    if (top === el || el.contains(top)) return b;
    return el.labels && Array.from(el.labels).some(l => l.contains(top)) ? b : null;
  };
  const valueOf = (el, field) => {
    const box = el.tagName === 'LABEL' ? el.control : el;
    if (/^(checkbox|radio)$/.test(box.type || '')) return box.checked ? 'on' : 'off';
    if (box.tagName === 'SELECT') return clean(box.selectedOptions[0] && box.selectedOptions[0].text);
    if (!field) return '';
    if (box.type === 'password') return box.value ? '(hidden)' : '';
    return clean(box.value !== undefined ? box.value : box.innerText);
  };
  const out = [];
  for (const el of document.querySelectorAll(CONTROL + ',' + TEXT)) {
    const control = el.matches(CONTROL);
    const tick = /^(checkbox|radio)$/.test(el.type || '');
    if (el.tagName === 'LABEL' && !/^(checkbox|radio)$/.test((el.control || {}).type)) continue;
    if (tick && el.labels && Array.from(el.labels).some(onTop)) continue;
    if (!control && el.parentElement && el.parentElement.closest(CONTROL)) continue;
    const b = onTop(el);
    if (!b) continue;
    const field = el.isContentEditable || (/^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName) &&
      !/^(button|submit|reset|checkbox|radio|image|range|color|file)$/.test(el.type));
    const name = nameOf(el);
    if (!control && !name) continue;
    const prose = el.tagName === 'A' && getComputedStyle(el).display === 'inline' && el.closest('p,li,dd,td,blockquote,figcaption');
    const inline = !!prose && clean(prose.innerText).length > clean(el.innerText).length + 10;
    const options = el.tagName === 'SELECT' ? Array.from(el.options).map(o => clean(o.text)) : [];
    out.push({kind: field ? 'field' : control ? 'button' : 'text', name: name.slice(0, 200),
              value: valueOf(el, field).slice(0, 80), x: b.x, y: b.y, w: b.w, h: b.h, inline, options});
    if (out.length >= 120) break;
  }
  return out;
}`;
const CHOOSE_JS = `([x, y, want]) => {
  ${VIEW}
  const at = document.elementFromPoint(...v.toPage(x, y));
  const sel = at && (at.closest('select') || (at.closest('label') || {}).control);
  if (!sel || sel.tagName !== 'SELECT') return {error: 'no drop-down list at this position'};
  if (sel.disabled) return {error: 'this drop-down list is disabled'};
  const norm = s => (s || '').replace(/\\s+/g, ' ').trim().toLowerCase();
  const usable = o => !o.disabled && !(o.parentElement.tagName === 'OPTGROUP' && o.parentElement.disabled);
  const opt = Array.from(sel.options).find(o => norm(o.text) === norm(want) || norm(o.value) === norm(want));
  if (!opt) return {error: 'no such option; the list has: ' + Array.from(sel.options).map(o => o.text.trim()).join(' | ')};
  if (!usable(opt)) return {error: 'this option is disabled'};
  sel.value = opt.value;
  sel.dispatchEvent(new Event('input', {bubbles: true}));
  sel.dispatchEvent(new Event('change', {bubbles: true}));
  return {ok: true, chosen: opt.text.trim()};
}`;
const SELECT_FOCUSED_JS = `() => { const el = document.activeElement;
  const text = !!el && (el.isContentEditable || el.tagName === 'TEXTAREA' || (el.tagName === 'INPUT' &&
    !/^(button|submit|reset|checkbox|radio|image|range|color|file|hidden)$/.test(el.type)));
  if (text && el.isContentEditable) document.execCommand('selectAll');
  else if (text && typeof el.select === 'function') el.select();
  return text; }`;
function listingLines(elements) {
  const seen = new Set();
  const out = [];
  for (const e of elements) {
    if (!["field", "button", "text"].includes(e.kind)) continue;
    const cx = Math.round(e.x + e.w / 2), cy = Math.round(e.y + e.h / 2);
    let extra = e.value && e.value !== e.name ? ` value "${String(e.value).slice(0, 40)}"` : "";
    if (e.options && e.options.length) {
      const shown = e.options.slice(0, 20), rest = e.options.length - 20;
      extra += ` options "${shown.join(" | ")}"` + (rest > 0 ? ` and ${rest} more (choose takes any by its text)` : "");
    }
    const line = `- ${e.kind} "${String(e.name || e.value || "").slice(0, 70)}"${extra} centre=(${cx},${cy})`;
    if (!seen.has(line)) {
      seen.add(line);
      out.push(line);
    }
  }
  return out.join("\n");
}
async function snapshot(structured) {
  await Promise.all([...refs.values()].map(h => h.dispose().catch(() => {})));
  refs.clear();
  const rows = [];
  const elements = [];
  for (const frame of page.frames()) {
    if (frame.url() !== "about:blank" && new URL(frame.url()).origin !== origin) continue;
    const handles = await frame.locator(`${editable},button,a[href],input[type=checkbox],input[type=radio],input[type=submit],[role=button],[role=checkbox],[role=tab],[role=menuitem],[role=option],[role=link],summary,select`).filter({visible:true}).elementHandles();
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
        return [field ? "field" : el.getAttribute("role") || el.localName,name.trim().replace(/\s+/g," ").slice(0,100),state];
      },editable);
      const ref = "@e" + (refs.size+1);
      refs.set(ref,h);
      rows.push(`- ${ref} ${kind} ${JSON.stringify(label)} centre=(${Math.round(box.x+box.width/2)},${Math.round(box.y+box.height/2)}) ${state}`);
      elements.push({ kind, name: label, x: box.x, y: box.y, w: box.width, h: box.height, inline: false });
    }
  }
  const {width,height} = page.viewportSize();
  const aria = await page.locator("body").ariaSnapshot().catch(() => "");
  const listed = structured ? [] : await page.evaluate(eval(ELEMENTS_JS)).catch(() => []);
  return {
    tree: [`Viewport ${width}x${height} CSS px`,...rows,aria].join("\n").slice(0,30000),
    // Keep control references and page text in separate budgets for large grids.
    controls: rows.join("\n"),
    accessible: aria.replace(/(textbox|searchbox|spinbutton)([^\n]*?): [^\n]*/g, "$1$2: [redacted]"),
    listing: listingLines(listed),
    a11y: a11yCheck(listed.length ? listed : elements, width, height),
    tabs: pages.length || 1,
  };
}
async function toInput(x, y) {
  if (engineName !== "chromium") return [x, y];
  const [s, ox, oy] = await page.evaluate(() => {
    const v = window.visualViewport;
    return v ? [v.scale, v.offsetLeft, v.offsetTop] : [1, 0, 0];
  });
  return [x / s + ox, y / s + oy];
}
async function hold(x, y) {
  const {width, height} = page.viewportSize();
  if (!(x >= 0 && x < width && y >= 0 && y < height)) throw Error("Long press outside viewport");
  if (engineName === "chromium") {
    const cdp = await page.context().newCDPSession(page);
    const [ix, iy] = await toInput(x, y);
    await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: ix, y: iy }] });
    await page.waitForTimeout(1000);
    await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await cdp.detach();
    return;
  }
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.waitForTimeout(1000);
  await page.mouse.up();
}
async function scrollPage(dir) {
  const {width, height} = page.viewportSize();
  const dy = Math.round(height * 0.6) * (dir === "up" ? -1 : 1);
  if (engineName === "chromium") {
    const [x, y] = await toInput(width / 2, height / 2);
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Input.synthesizeScrollGesture", {
      x, y, yDistance: -dy, gestureSourceType: "touch", speed: 1200,
    });
    await cdp.detach();
    return;
  }
  await page.mouse.wheel(0, dy);
}
async function swipe(x1, y1, x2, y2) {
  const {width, height} = page.viewportSize();
  for (const [x, y] of [[x1, y1], [x2, y2]]) {
    if (!(x >= 0 && x < width && y >= 0 && y < height)) throw Error("Swipe outside viewport");
  }
  const steps = [];
  for (let i = 0; i <= 12; i++)
    steps.push([x1 + (x2 - x1) * i / 12, y1 + (y2 - y1) * i / 12]);
  if (engineName === "chromium") {
    const cdp = await page.context().newCDPSession(page);
    const points = [];
    for (const [x, y] of steps) points.push(await toInput(x, y));
    const [x, y] = points[0];
    await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    for (const [x, y] of points.slice(1)) {
      await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x, y }] });
      await page.waitForTimeout(20);
    }
    await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await cdp.detach();
    return;
  }
  const pan = await page.evaluate(([x, y, dx, dy]) => {
    const vv = window.visualViewport;
    const S = vv ? vv.scale : 1, ox = vv ? vv.offsetLeft : 0, oy = vv ? vv.offsetTop : 0;
    const toPage = (x, y) => [x / S + ox, y / S + oy];
    const start = document.elementFromPoint(...toPage(x, y));
    const vertical = Math.abs(dy) >= Math.abs(dx);
    const d = (vertical ? dy : dx) / S;
    for (let el = start; el; el = el.parentElement) {
      const ta = getComputedStyle(el).touchAction;
      if (ta === "none" || (ta.includes("pan") && !ta.includes(vertical ? "pan-y" : "pan-x")
          && !(vertical ? /pan-(up|down)/ : /pan-(left|right)/).test(ta))) return "blocked";
    }
    const canMove = (el, pos, size, view) => d > 0 ? el[pos] + el[view] < el[size] - 1 : el[pos] > 0;
    const [pos, size, view, flow] = vertical ? ["scrollTop", "scrollHeight", "clientHeight", "overflowY"]
                                             : ["scrollLeft", "scrollWidth", "clientWidth", "overflowX"];
    for (let el = start; el && el !== document.documentElement && el !== document.body; el = el.parentElement) {
      if (/(auto|scroll)/.test(getComputedStyle(el)[flow]) && canMove(el, pos, size, view)) {
        el.scrollBy(vertical ? 0 : d, vertical ? d : 0); return "scrolled";
      }
    }
    const root = document.scrollingElement || document.documentElement;
    if (!canMove(root, pos, size, view)) return "none";
    window.scrollBy(vertical ? 0 : d, vertical ? d : 0); return "scrolled";
  }, [x1, y1, x1 - x2, y1 - y2]);
  if (pan === "scrolled") return;
  await page.mouse.move(steps[0][0], steps[0][1]);
  await page.mouse.down();
  for (const [x, y] of steps.slice(1)) await page.mouse.move(x, y);
  await page.mouse.up();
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
// Keep the event stream out of the CLI transcript and the run database.
let pendingWrites = Promise.resolve();
const pendingReads = new Set();
async function startReplay(context, dir, recorder) {
  const file = path.join(dir, "rrweb.jsonl");
  const binding = "__mta_" + require("node:crypto").randomBytes(12).toString("hex");
  function write(event) {
    const line = JSON.stringify(event) + "\n";
    pendingWrites = pendingWrites.then(() => fs.appendFile(file, line, { mode: 0o600 }))
      .catch(e => note("Replay write failed: " + e.code));
    return pendingWrites;
  }
  function redact(text) {
    return text.slice(0, 4096)
      .replace(/(https?:\/\/[^\s?#]+)[?#]\S*/gi, "$1")
      .replace(/(bearer\s+|(?:password|token|authorization|cookie)["']?\s*[:=]\s*["']?)[^"'\s,;]+/gi, "$1***");
  }
  function log(channel, text) {
    const message = redact(text);
    write({ type: 5, timestamp: Date.now(), data: { tag: "multara-log", payload: { channel, message } } });
  }
  function sanitizeConsole(event) {
    const data = event.data.payload;
    data.trace = [];
    data.payload = data.payload.slice(0, 30).map(raw => {
      try {
        const clean = JSON.stringify(JSON.parse(raw), (key, value) =>
          /password|token|cookie|authorization|secret|api[-_]?key/i.test(key)
            ? "***" : typeof value === "string" ? redact(value) : value);
        return clean.length <= 65536 ? clean : JSON.stringify("…");
      } catch { return JSON.stringify(redact(String(raw))); }
    });
    return event;
  }
  // CSSOM access can fail for cross-origin sheets. Archive the stylesheet
  // actually loaded by the browser without making additional page requests.
  const sheets = new Set();
  async function captureStyle(req) {
    const response = await req.response();
    if (!response?.ok() || !/^text\/css\b/i.test(response.headers()["content-type"] || "")) return;
    const bytes = await response.body();
    if (bytes.length > 5 * 1024 * 1024) return;
    const css = bytes.toString("utf8");
    for (let source = req; source; source = source.redirectedFrom()) {
      const url = source.url();
      if (sheets.has(url)) continue;
      sheets.add(url);
      write({ type: 5, timestamp: Date.now(), data: { tag: "multara-css", payload: { url, css } } });
    }
  }
  const images = new Set();
  let imageBytes = 0;
  async function captureImage(req) {
    if (images.has(req.url()) || imageBytes >= 32 * 1024 * 1024) return;
    const response = await req.response();
    if (!response?.ok()) return;
    const mime = response.headers()["content-type"]?.split(";")[0].trim().toLowerCase();
    if (!/^image\/(png|jpeg|gif|webp|avif|svg\+xml)$/.test(mime)) return;
    const bytes = await response.body();
    if (images.has(req.url()) || bytes.length > 5 * 1024 * 1024 || imageBytes + bytes.length > 32 * 1024 * 1024) return;
    images.add(req.url());
    imageBytes += bytes.length;
    const src = "data:" + mime + ";base64," + bytes.toString("base64");
    write({ type: 5, timestamp: Date.now(), data: { tag: "multara-image", payload: { url: req.url(), src } } });
  }
  const fonts = new Set();
  async function captureFont(req) {
    const response = await req.response();
    if (!response?.ok()) return;
    const bytes = await response.body();
    const kind = { wOFF: "woff", wOF2: "woff2", OTTO: "otf", "\x00\x01\x00\x00": "ttf" }[bytes.toString("latin1", 0, 4)];
    if (!kind || bytes.length > 5 * 1024 * 1024) return;
    const url = req.url().split("#")[0];
    if (fonts.has(url)) return;
    fonts.add(url);
    const src = "data:font/" + kind + ";base64," + bytes.toString("base64");
    write({ type: 5, timestamp: Date.now(), data: { tag: "multara-font", payload: { url, src } } });
  }
  context.on("requestfinished", req => {
    const capture = req.resourceType() === "font" ? captureFont :
      req.resourceType() === "stylesheet" ? captureStyle :
      req.resourceType() === "image" ? captureImage : null;
    if (!capture) return;
    const task = capture(req).catch(() => {}).finally(() => pendingReads.delete(task));
    pendingReads.add(task);
  });
  const starts = new WeakMap();
  context.on("request", req => starts.set(req, Date.now()));
  function network(req, status) {
    const url = new URL(req.url());
    if (!["http:", "https:"].includes(url.protocol)) return;
    const ms = Date.now() - (starts.get(req) ?? Date.now());
    log("network", [status, req.method(), url.origin + url.pathname, ms + "ms", req.resourceType()].join(" "));
  }
  context.on("response", response => network(response.request(), response.status()));
  context.on("requestfailed", req => network(req, req.failure()?.errorText || "failed"));
  await context.exposeBinding(binding, ({ page: source, frame }, event) => {
    if (source !== page || frame !== source.mainFrame()) return;
    if (typeof event === "string") return write(event);
    if (event?.type === 6 && event.data?.plugin === "rrweb/console@1")
      return write(sanitizeConsole(event));
  });
  await context.addInitScript({ content: `
    if (window === window.top) {
      (function () {
        ${recorder}
        const send = window["${binding}"];
        const consolePlugin = rrweb.getRecordConsolePlugin();
        // rrweb installs plugins after DOMContentLoaded. Cover boot messages
        // with the same observer, releasing it before rrweb takes ownership.
        if (document.readyState === "loading") {
          const stop = consolePlugin.observer(payload => send({
            type: 6, timestamp: Date.now(), data: { plugin: consolePlugin.name, payload }
          }).catch(() => {}), window, consolePlugin.options);
          window.addEventListener("DOMContentLoaded", stop, { once: true, capture: true });
        }
        rrweb.record({
          recordAfter: "DOMContentLoaded",
          plugins: [consolePlugin],
          packFn(event) {
            if (event.type === 6) return event; // redact before writing to disk
            if (event.type === 4) event.data.href = location.origin + location.pathname;
            return rrweb.pack(event);
          },
          maskAllInputs: true,
          inlineStylesheet: true,
          blockSelector: "[data-private], [data-rr-block]",
          sampling: { mousemove: 100, scroll: 150 },
          emit(packed) { send(packed).catch(() => {}); }
        });
      }).call(window);
    }` });
}

async function act({
  shot,
  op,
  value,
  persona,
  engine,
  width,
  height = 850,
  videoDir,
  recorder,
  blocks,
  offline,
}) {
  let point, hit;
  if (op === "open") {
    origin = new URL(value).origin;
    const preset = devices[persona?.device.emulate] || {};
    engineName =
      (engine || preset.defaultBrowserType) === "webkit" ? "webkit" : "chromium";
    const driver = engineName === "webkit" ? webkit : chromium;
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
      ...(width ? { viewport: { width, height } } : {}),
      serviceWorkers: "block",
      ...(videoDir ? { recordVideo: { dir: videoDir } } : {}),
    });
    if (videoDir && recorder) await startReplay(page.context(), videoDir, recorder);
    page.setDefaultTimeout(8000);
    blockedHosts = (blocks || []).filter(Boolean);
    if (blockedHosts.length) {
      await page.context().route(blockedUrl, (route) => {
        const req = route.request();
        if (req.isNavigationRequest())
          note("link to a blocked host, not loaded: " + req.url());
        return route.abort("blockedbyclient");
      });
      await page.context().routeWebSocket(blockedUrl, (ws) => ws.close());
    }
    watch(page);
    pages = [page];
    page.context().on("page", (opened) => {
      watch(opened);
      pages.push(opened);
      page = opened;
      note("a new tab opened (back closes it)");
    });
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
    const [ix, iy] = await toInput(x, y);
    hit = await page.evaluate(([x, y]) => {
      const el = document.elementFromPoint(x, y);
      if (!el) return "outside document";
      const target = el.closest("button,a,input,select,textarea,[role]") || el;
      const label = target.getAttribute("aria-label") || (target.innerText || "").trim();
      const role = target.getAttribute("role") || target.localName;
      return label && label.length <= 60 ? role + " " + JSON.stringify(label) : role;
    }, [ix, iy]);
    if (await page.evaluate(()=>navigator.maxTouchPoints>0)) await page.touchscreen.tap(ix, iy);
    else await page.mouse.click(ix, iy);
  } else if (op === "swipe") {
    const [x1, y1, x2, y2] = String(value || "").trim().split(/\s+/).map(Number);
    if (![x1, y1, x2, y2].every(Number.isFinite)) throw Error("Expected X1 Y1 X2 Y2");
    const size = page.viewportSize();
    if (size) point = [x2 / size.width, y2 / size.height];
    await swipe(x1, y1, x2, y2);
  } else if (op === "type") {
    if (!await page.evaluate(eval(SELECT_FOCUSED_JS))) throw Error("Tap an editable field first");
    await page.keyboard.insertText(value == null ? "" : String(value));
  } else if (op === "enter") {
    await page.keyboard.press("Enter");
  } else if (op === "long-press") {
    const [x, y] = String(value || "").trim().split(/\s+/).map(Number);
    if (![x, y].every(Number.isFinite)) throw Error("Expected X Y");
    const size = page.viewportSize();
    if (size) point = [x / size.width, y / size.height];
    await hold(x, y);
  } else if (op === "choose") {
    const parts = String(value || "").trim().split(/\s+/);
    const x = Number(parts[0]), y = Number(parts[1]), want = parts.slice(2).join(" ");
    if (![x, y].every(Number.isFinite) || !want) throw Error('Expected X Y "option"');
    const size = page.viewportSize();
    if (size) point = [x / size.width, y / size.height];
    const picked = await page.evaluate(eval(CHOOSE_JS), [x, y, want]);
    if (picked?.error) throw Error(picked.error);
  } else if (op === "reload") {
    await page.reload({ timeout: 30000 });
  } else if (op === "back") {
    const can = await page.evaluate(() => window.navigation ? navigation.canGoBack : history.length > 1).catch(() => true);
    if (pages.length > 1 && !can) {
      const closing = page;
      pages = pages.filter((item) => item !== closing && !item.isClosed());
      await closing.close().catch(() => {});
      page = pages[pages.length - 1] || page;
    } else {
      await page.goBack({ timeout: 15000 }).catch(() => {});
      if (pages[0] === page && page.url() === "about:blank")
        await page.goForward({ timeout: 15000 }).catch(() => {});
    }
  } else if (op === "scroll") await scrollPage(value);
  else if (op !== "snapshot") throw Error("Unknown action");
  if (op === "snapshot") {
    await page.waitForLoadState("domcontentloaded", { timeout: 10000 }).catch(() => {});
    await page.waitForTimeout(300);
  } else {
    await page.waitForTimeout(shot === false ? 300 : 1000);
  }
  const scroll = await page.evaluate(() => {
    const el = document.scrollingElement || document.documentElement;
    return {
      scroll: Math.round(el.scrollTop),
      max: Math.max(0, Math.round(el.scrollHeight - el.clientHeight)),
    };
  }).catch(() => ({ scroll: 0, max: 0 }));
  const seen = await snapshot(shot === false);
  if (captureDir && (op !== "snapshot" || shot === undefined)) {
    const click = latestCapture && (op === "click" || op === "tap")
      ? { source: latestCapture, point } : undefined;
    await captureStep(seen.tree, click);
  }
  return {
    point,
    hit,
    capture: latestCapture,
    video: await page.video()?.path(),
    ...(shot === false
      ? { controls: seen.controls, accessible: seen.accessible }
      : { tree: seen.tree, listing: seen.listing }),
    tabs: seen.tabs,
    a11y: seen.a11y,
    width: page.viewportSize().width,
    height: page.viewportSize().height,
    image: shot === false || (captureDir && !shot) ? undefined : (await page.screenshot({scale:"css"})).toString("base64"),
    url: page.url(),
    title: await page.title().catch(() => ""),
    scroll: scroll.scroll,
    max: scroll.max,
    logs: op === "snapshot" && shot !== false ? eventsOut() : [],
  };
}
(async () => {
  try {
    for await (const line of input) {
      let action;
      const before = captureIndex;
      try {
        action = JSON.parse(line);
        console.log(JSON.stringify(await act(action)));
      } catch (e) {
        let error = e.message;
        if (captureDir && page && action && action.op !== "snapshot" && before === captureIndex) {
          const tree = await page.locator("body").ariaSnapshot().catch(() => "");
          const file = await captureStep(tree).catch(() => null);
          if (file) error += "\nScreenshot: " + file;
        }
        console.log(JSON.stringify({ error }));
      }
    }
  } finally {
    await Promise.all(pendingReads);
    await page?.context().close();
    await pendingWrites;
    await browser?.close();
  }
})();
