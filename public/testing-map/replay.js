// Dynamic stylesheets arrive as a link followed by an attribute mutation.
// Rebuild them inline so fast-forward and initial playback use the same CSS.
function restoreStyles(events, assets, sheets) {
  const links = new Map();
  const embed = css => css.replace(/url\(\s*(['"]?)(https?:\/\/[^'")]+)\1\s*\)/gi,
    (original, _, url) => assets.has(url) ? 'url("' + assets.get(url) + '")' : original);
  function embedAttributes(attrs) {
    if (!attrs) return;
    if (assets.get(attrs.src)?.startsWith("data:image/")) {
      attrs.src = assets.get(attrs.src);
      delete attrs.srcset;
    }
    if (typeof attrs.style === "string") attrs.style = embed(attrs.style);
  }
  function visit(node) {
    if (!node) return;
    const attrs = node.attributes;
    if (node.tagName === "img" || node.tagName === "source") embedAttributes(attrs);
    else if (typeof attrs?.style === "string") attrs.style = embed(attrs.style);
    if (node.tagName === "link" && attrs?.rel === "stylesheet") {
      links.set(node.id, attrs);
      const href = attrs.href;
      if (sheets.has(href) && !attrs._cssText) {
        attrs._cssText = sheets.get(href).replace(/url\(\s*(['"]?)([^'")]+)\1\s*\)/gi, (raw, _, path) => {
          try { return 'url("' + new URL(path, href).href + '")'; } catch { return raw; }
        });
        delete attrs.rel;
        delete attrs.href;
      }
    }
    if (typeof attrs?._cssText === "string") attrs._cssText = embed(attrs._cssText);
    if (node.isStyle && typeof node.textContent === "string") node.textContent = embed(node.textContent);
    node.childNodes?.forEach(visit);
  }
  for (const event of events) {
    if (event.type === 2) {
      links.clear();
      visit(event.data.node);
    } else if (event.type === 3 && event.data.source === 0) {
      for (const add of event.data.adds || []) visit(add.node);
      for (const { id, attributes } of event.data.attributes || []) {
        embedAttributes(attributes);
        if (typeof attributes._cssText !== "string") continue;
        attributes._cssText = embed(attributes._cssText);
        const link = links.get(id);
        if (link && !link._cssText && attributes._cssText) {
          link._cssText = attributes._cssText;
          delete link.href;
          delete link.rel;
          delete attributes._cssText;
        }
      }
    }
  }
}

// Keep diagnostic events off the rrweb timeline. A background request should
// not extend an otherwise idle interval.
window.addEventListener("message", ({ source, data }) => {
  if (source !== parent) return;
  if (data?.type !== "play") return;
  try {
    const events = [], logs = [], assets = new Map(), sheets = new Map();
    let timestamp;
    const consolePlugin = rrwebReplay.getReplayConsolePlugin({
      replayLogger: new Proxy(Object.create(null), {
        get: (_, level) => ({ payload }) => {
          const args = payload.map(text => JSON.parse(text));
          const message = "[" + level + "] " + args.map(v => typeof v === "string" ? v : JSON.stringify(v)).join(" ");
          logs.push({ timestamp, args, message, channel: "console" });
        },
      }),
    });
    for (const line of data.lines.trim().split("\n")) {
      const event = rrwebReplay.unpack(JSON.parse(line));
      if (event.type === 6 && event.data?.plugin === "rrweb/console@1") {
        timestamp = event.timestamp;
        consolePlugin.handler(event, true, { replayer: { config: { showWarning: false } } });
      } else if (event.type === 5 && event.data?.tag === "multara-css") {
        const { url, css } = event.data.payload;
        sheets.set(url, css);
      } else if (event.type === 5 && event.data?.tag === "multara-image") {
        const { url, src } = event.data.payload;
        if (/^data:image\/(png|jpeg|gif|webp|avif|svg\+xml);base64,[A-Za-z0-9+/=]+$/.test(src)) assets.set(url, src);
      } else if (event.type === 5 && event.data?.tag === "multara-font") {
        const { url, src } = event.data.payload;
        if (/^data:font\/[a-z0-9]+;base64,[A-Za-z0-9+/=]+$/.test(src)) assets.set(url, src);
      } else if (event.type === 5 && event.data?.tag === "multara-log") {
        logs.push({ ...event.data.payload, timestamp: event.timestamp });
      } else events.push(event);
    }
    if (!events.some(event => event.type === 2)) throw Error("Missing snapshot");
    events.sort((a,b) => a.timestamp - b.timestamp);
    restoreStyles(events, assets, sheets);
    // A response or terminal result can arrive after the final DOM mutation.
    const end = logs.reduce((t, entry) => Math.max(t, entry.timestamp), data.terminalEnd || 0);
    if (end > events.at(-1).timestamp) {
      events.push({ type: 5, timestamp: end, data: { tag: "multara-end", payload: {} } });
    }
    const start = events[0].timestamp;
    const viewport = events.find(event => event.type === 4)?.data;
    const size = () => {
      const width = viewport?.width || innerWidth, height = viewport?.height || innerHeight;
      const scale = Math.max(0.01, Math.min(1, innerWidth / width, (innerHeight - 80) / height));
      return { width: Math.round(width * scale), height: Math.round(height * scale) };
    };
    const player = new rrwebPlayer({
      target: document.body,
      props: { events, ...size(), maxScale: 1, showWarning: false, autoPlay: true, speedOption: [1, 2, 4, 8], skipInactive: true },
    });
    parent.postMessage({ type: "diagnostics", logs }, "*");
    player.addEventListener("ui-update-current-time", ({ payload }) => {
      parent.postMessage({ type: "position", timestamp: start + payload }, "*");
    });
    window.addEventListener("resize", () => {
      if (document.fullscreenElement) return;
      player.$set(size());
      requestAnimationFrame(() => player.triggerResize());
    });
  } catch {
    parent.postMessage({ type: "replay-error" }, "*");
  }
});
