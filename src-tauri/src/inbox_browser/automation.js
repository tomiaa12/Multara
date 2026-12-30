(function (global) {
  if (global.__multaraBrowser) return;
  var refs = new Map();
  var jobs = {};

  function sleep(ms) { return new Promise(function (r) { setTimeout(r, ms == null ? 20 : ms); }); }
  function norm(text) { return text == null ? "" : String(text).replace(/\s+/g, " ").trim(); }
  function clip(text, max) {
    var s = norm(text); max = max || 80;
    return s.length <= max ? s : s.slice(0, max) + "…";
  }
  function esc(s) { return global.CSS && CSS.escape ? CSS.escape(s) : String(s).replace(/[^a-zA-Z0-9_-]/g, "\\$&"); }
  function isVisible(el) {
    if (!(el instanceof Element)) return false;
    var style = getComputedStyle(el);
    if (style.display === "none" || style.visibility === "hidden" || style.opacity === "0") return false;
    var r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }
  function role(el) {
    var given = el.getAttribute("role");
    if (given) return given;
    var tag = el.tagName.toLowerCase();
    var type = (el.getAttribute("type") || "").toLowerCase();
    if (tag === "a" && el.hasAttribute("href")) return "link";
    if (tag === "button" || tag === "summary") return "button";
    if (tag === "input") {
      if (type === "checkbox" || type === "radio") return type;
      if (["submit", "button", "reset", "file", "image"].indexOf(type) >= 0) return "button";
      if (type === "range") return "slider";
      return "textbox";
    }
    if (tag === "textarea") return "textbox";
    if (tag === "select") return "combobox";
    if (tag === "img") return "image";
    if (/^h[1-6]$/.test(tag)) return "heading";
    if (el.isContentEditable) return "textbox";
    return tag;
  }
  function nameOf(el) {
    var label = el.getAttribute("aria-label");
    if (label) return clip(label);
    var by = el.getAttribute("aria-labelledby");
    if (by) {
      var parts = by.split(/\s+/).map(function (id) { var n = document.getElementById(id); return n ? n.innerText : ""; }).join(" ");
      if (parts.trim()) return clip(parts);
    }
    if (el.labels && el.labels.length) {
      var l = clip(el.labels[0].innerText);
      if (l) return l;
    }
    if (el.tagName === "IMG") return clip(el.getAttribute("alt") || el.getAttribute("title"));
    if (el.tagName === "INPUT" || el.tagName === "TEXTAREA") {
      var t = el.type;
      if (t === "submit" || t === "button" || t === "reset") return clip(el.value);
      return clip(el.getAttribute("placeholder") || el.getAttribute("name") || el.getAttribute("title") || (t === "password" ? "" : el.value));
    }
    return clip(el.innerText || el.getAttribute("title") || el.value);
  }
  function cssPath(el) {
    if (!(el instanceof Element)) return "";
    if (el.id) return "#" + esc(el.id);
    var parts = [];
    var node = el;
    while (node && node.nodeType === 1 && node !== document.documentElement && parts.length < 8) {
      var tag = node.tagName.toLowerCase();
      if (node.id) { parts.unshift("#" + esc(node.id)); break; }
      var same = node.parentElement ? Array.prototype.filter.call(node.parentElement.children, function (c) { return c.tagName === node.tagName; }) : [];
      parts.unshift(same.length > 1 ? tag + ":nth-of-type(" + (same.indexOf(node) + 1) + ")" : tag);
      if (document.querySelectorAll(parts.join(" > ")).length === 1) break;
      node = node.parentElement;
    }
    return parts.join(" > ");
  }
  function valueOf(el) {
    if (el instanceof HTMLInputElement && el.type === "password") return el.value ? "••••" : "";
    if (el instanceof HTMLInputElement && (el.type === "checkbox" || el.type === "radio")) return String(el.checked);
    if ("value" in el && !(el instanceof HTMLButtonElement)) return String(el.value == null ? "" : el.value);
    if (el.isContentEditable) return norm(el.innerText);
    return "";
  }
  function describe(el) {
    var r = el.getBoundingClientRect();
    return {
      selector: cssPath(el),
      tag: el.tagName.toLowerCase(),
      name: nameOf(el),
      x: Math.round(r.x + r.width / 2),
      y: Math.round(r.y + r.height / 2),
    };
  }

  var INTERACTIVE = [
    "a[href]", "button", "input:not([type=hidden])", "textarea", "select", "summary",
    "[contenteditable=''], [contenteditable='true']",
    "[role=button]", "[role=link]", "[role=textbox]", "[role=checkbox]", "[role=radio]",
    "[role=combobox]", "[role=menuitem]", "[role=tab]", "[role=switch]", "[role=option]",
    "[role=slider]", "[onclick]", "[tabindex]:not([tabindex='-1'])",
    "h1", "h2", "h3", "h4", "label", "img[alt]",
  ].join(",");

  function snapshot(args) {
    var max = Math.min(Math.max(Number(args.maxNodes) || 120, 1), 400);
    refs = new Map();
    var nodes = [];
    var list = document.querySelectorAll(INTERACTIVE);
    for (var i = 0; i < list.length && nodes.length < max; i++) {
      var el = list[i];
      if (!isVisible(el)) continue;
      var ref = "e" + (nodes.length + 1);
      refs.set(ref, el);
      var r = el.getBoundingClientRect();
      var node = { ref: ref, role: role(el), name: nameOf(el), tag: el.tagName.toLowerCase() };
      var type = el.getAttribute("type");
      if (type) node.type = type;
      var value = valueOf(el);
      if (value && !/^(button|checkbox|radio)$/.test(node.role)) node.value = clip(value, 60);
      var ph = el.getAttribute("placeholder");
      if (ph) node.placeholder = ph;
      if (el.disabled || el.getAttribute("aria-disabled") === "true") node.disabled = true;
      if (type === "checkbox" || type === "radio") node.checked = !!el.checked;
      else if (el.hasAttribute("aria-checked")) node.checked = el.getAttribute("aria-checked") === "true";
      if (el.tagName === "A") node.href = el.getAttribute("href") || "";
      node.rect = { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) };
      nodes.push(node);
    }
    var tree = nodes.map(function (n) {
      return "[" + n.ref + "] " + n.role + (n.name ? ' "' + n.name + '"' : "") + (n.value ? ' value="' + n.value + '"' : "") +
        (n.checked != null ? " checked=" + n.checked : "") + (n.disabled ? " disabled" : "");
    }).join("\n");
    return { url: location.href, title: document.title, count: nodes.length, tree: tree, nodes: nodes };
  }

  function requireRef(ref) {
    var el = refs.get(String(ref));
    if (!el) throw new Error('Unknown or stale ref "' + ref + '". Run `multara browser snapshot` first.');
    if (!el.isConnected) throw new Error('Ref "' + ref + '" is no longer in the document. Run `multara browser snapshot` again.');
    return el;
  }

  function findByText(text) {
    var needle = norm(text);
    if (!needle) return null;
    var candidates = Array.prototype.filter.call(document.querySelectorAll(INTERACTIVE), isVisible);
    var i;
    for (i = 0; i < candidates.length; i++) if (nameOf(candidates[i]) === needle) return candidates[i];
    for (i = 0; i < candidates.length; i++) if (nameOf(candidates[i]).indexOf(needle) !== -1) return candidates[i];
    if (!document.body) return null;
    var all = document.body.querySelectorAll("*");
    var exact = null, partial = null;
    for (i = 0; i < all.length; i++) {
      var el = all[i];
      if (/^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE)$/.test(el.tagName)) continue;
      var raw = el.textContent || "";
      if (raw.indexOf(needle.split(" ")[0]) === -1) continue;
      if (!isVisible(el)) continue;
      var label = norm(el.innerText != null ? el.innerText : raw);
      if (label === needle) exact = el;
      else if (label.indexOf(needle) !== -1 && (!partial || partial.contains(el))) partial = el;
    }
    return exact || partial;
  }

  function hasTarget(args) { return !!(args.ref || args.selector || args.text); }
  function resolve(args) {
    if (args.ref) return requireRef(args.ref);
    if (args.selector) {
      var list = document.querySelectorAll(args.selector);
      if (!list.length) throw new Error('No element matches selector "' + args.selector + '"');
      for (var i = 0; i < list.length; i++) if (isVisible(list[i])) return list[i];
      return list[0];
    }
    if (args.text) {
      var el = findByText(args.text);
      if (!el) throw new Error('No visible element matches text "' + args.text + '"');
      return el;
    }
    throw new Error("Pass --ref, --selector or --text");
  }
  function reveal(el) {
    var r = el.getBoundingClientRect();
    if (r.top < 0 || r.left < 0 || r.bottom > innerHeight || r.right > innerWidth) {
      el.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
    }
  }
  function point(args) {
    if (hasTarget(args)) {
      var el = resolve(args);
      reveal(el);
      var r = el.getBoundingClientRect();
      return { el: el, x: r.x + r.width / 2, y: r.y + r.height / 2 };
    }
    if (args.x != null && args.y != null) {
      var x = Number(args.x), y = Number(args.y);
      var hit = document.elementFromPoint(x, y);
      if (!hit) throw new Error("No element at " + x + "," + y);
      return { el: hit, x: x, y: y };
    }
    throw new Error("Pass --ref, --selector, --text or --x and --y");
  }
  function mouse(el, type, x, y, extra) {
    var init = Object.assign({ bubbles: true, cancelable: true, composed: true, view: window, clientX: x, clientY: y }, extra || {});
    var ev;
    if (type.indexOf("pointer") === 0 && typeof PointerEvent === "function") {
      ev = new PointerEvent(type, Object.assign({ pointerId: 1, pointerType: "mouse", isPrimary: true }, init));
    } else ev = new MouseEvent(type, init);
    return el.dispatchEvent(ev);
  }
  function hoverAt(p) {
    ["pointerover", "pointerenter", "mouseover", "mouseenter", "pointermove", "mousemove"].forEach(function (t) {
      mouse(p.el, t, p.x, p.y, t.indexOf("enter") > 0 ? { bubbles: false } : {});
    });
  }
  function clickAt(p, button, count) {
    var b = button === "right" ? 2 : button === "middle" ? 1 : 0;
    var buttons = b === 2 ? 2 : b === 1 ? 4 : 1;
    hoverAt(p);
    for (var i = 1; i <= count; i++) {
      mouse(p.el, "pointerdown", p.x, p.y, { button: b, buttons: buttons, detail: i });
      var allowed = mouse(p.el, "mousedown", p.x, p.y, { button: b, buttons: buttons, detail: i });
      if (allowed && i === 1 && b === 0) {
        var focusable = p.el.closest("a[href],button,input,textarea,select,[tabindex],[contenteditable]");
        if (focusable && focusable.focus) focusable.focus({ preventScroll: true });
      }
      mouse(p.el, "pointerup", p.x, p.y, { button: b, buttons: 0, detail: i });
      mouse(p.el, "mouseup", p.x, p.y, { button: b, buttons: 0, detail: i });
      if (b === 0) mouse(p.el, "click", p.x, p.y, { button: 0, detail: i });
      else {
        mouse(p.el, "auxclick", p.x, p.y, { button: b, detail: i });
        if (b === 2) mouse(p.el, "contextmenu", p.x, p.y, { button: 2, detail: i });
      }
    }
    if (b === 0 && count >= 2) mouse(p.el, "dblclick", p.x, p.y, { button: 0, detail: 2 });
  }

  function editable(el) {
    if (el instanceof HTMLLabelElement && el.control) return el.control;
    if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement || el.isContentEditable) return el;
    var inner = el.querySelector && el.querySelector("input:not([type=hidden]),textarea,select,[contenteditable=''],[contenteditable='true']");
    if (inner) return inner;
    throw new Error("Element is not editable: " + cssPath(el));
  }
  function setNative(el, value) {
    var proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype
      : el instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
    var desc = Object.getOwnPropertyDescriptor(proto, "value");
    if (desc && desc.set) desc.set.call(el, value); else el.value = value;
  }
  function fire(el, type) { el.dispatchEvent(new Event(type, { bubbles: true, composed: true })); }
  function fillOne(target, value) {
    var el = editable(target);
    reveal(el);
    el.focus({ preventScroll: true });
    var text = value == null ? "" : String(value);
    if (el instanceof HTMLInputElement && (el.type === "checkbox" || el.type === "radio")) {
      var checked = value === true || text === "true" || text === "1" || text === "on" || (el.type === "radio" && text === el.value);
      if (el.checked !== checked) el.click();
    } else if (el instanceof HTMLSelectElement) {
      var opt = Array.prototype.find.call(el.options, function (o) { return o.value === text || norm(o.text) === norm(text); });
      if (!opt) throw new Error('No option "' + text + '" in ' + cssPath(el));
      setNative(el, opt.value);
      fire(el, "input"); fire(el, "change");
    } else if (el.isContentEditable && !(el instanceof HTMLInputElement) && !(el instanceof HTMLTextAreaElement)) {
      var range = document.createRange();
      range.selectNodeContents(el);
      var sel = getSelection(); sel.removeAllRanges(); sel.addRange(range);
      if (!document.execCommand(text ? "insertText" : "delete", false, text)) {
        el.textContent = text;
        fire(el, "input");
      }
    } else {
      setNative(el, text);
      fire(el, "input"); fire(el, "change");
    }
    return el;
  }

  var KEY_CODES = { Enter: 13, Tab: 9, Escape: 27, Backspace: 8, Delete: 46, " ": 32, Space: 32, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Home: 36, End: 35, PageUp: 33, PageDown: 34 };
  function keyEvent(el, type, key, mods) {
    var k = key === "Space" ? " " : key;
    var code = k === " " ? "Space" : /^[a-z]$/i.test(k) ? "Key" + k.toUpperCase() : /^[0-9]$/.test(k) ? "Digit" + k : k;
    var kc = KEY_CODES[key] || (k.length === 1 ? k.toUpperCase().charCodeAt(0) : 0);
    var ev = new KeyboardEvent(type, Object.assign({ key: k, code: code, bubbles: true, cancelable: true, composed: true, view: window }, mods || {}));
    try {
      Object.defineProperty(ev, "keyCode", { get: function () { return kc; } });
      Object.defineProperty(ev, "which", { get: function () { return kc; } });
    } catch (e) {}
    return el.dispatchEvent(ev);
  }
  function insertChar(el, ch) {
    if (el.isContentEditable && !(el instanceof HTMLInputElement) && !(el instanceof HTMLTextAreaElement)) {
      if (!document.execCommand("insertText", false, ch)) { el.textContent += ch; fire(el, "input"); }
      return;
    }
    var cur = el.value || "";
    var start = cur.length, end = cur.length;
    try { if (el.selectionStart != null) { start = el.selectionStart; end = el.selectionEnd; } } catch (e) {}
    var before = new InputEvent("beforeinput", { bubbles: true, cancelable: true, composed: true, data: ch, inputType: "insertText" });
    if (!el.dispatchEvent(before)) return;
    setNative(el, cur.slice(0, start) + ch + cur.slice(end));
    try { el.setSelectionRange(start + ch.length, start + ch.length); } catch (e) {}
    el.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, data: ch, inputType: "insertText" }));
  }
  function deleteBack(el) {
    if (el.isContentEditable && !(el instanceof HTMLInputElement) && !(el instanceof HTMLTextAreaElement)) { document.execCommand("delete"); return; }
    if (!(el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement)) return;
    var cur = el.value || "";
    var start = cur.length, end = cur.length;
    try { if (el.selectionStart != null) { start = el.selectionStart; end = el.selectionEnd; } } catch (e) {}
    if (start === end) start = Math.max(0, start - 1);
    setNative(el, cur.slice(0, start) + cur.slice(end));
    try { el.setSelectionRange(start, start); } catch (e) {}
    el.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, inputType: "deleteContentBackward" }));
  }
  function focusNext(el, back) {
    var list = Array.prototype.filter.call(document.querySelectorAll("a[href],button,input,textarea,select,[tabindex],[contenteditable='true']"), function (n) {
      return !n.disabled && n.tabIndex >= 0 && isVisible(n);
    });
    if (!list.length) return;
    var i = list.indexOf(el);
    var next = list[(i + (back ? -1 : 1) + list.length) % list.length];
    next.focus();
  }
  function press(el, key, mods) {
    var allowed = keyEvent(el, "keydown", key, mods);
    var plain = !mods.ctrlKey && !mods.metaKey && !mods.altKey;
    if (allowed) {
      var isInput = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
      if (key === "Enter" || key.length === 1 || key === "Space") allowed = keyEvent(el, "keypress", key, mods);
      if (allowed) {
        if (key === "Enter" && plain) {
          if (el instanceof HTMLTextAreaElement) insertChar(el, "\n");
          else if (el.isContentEditable && !isInput) document.execCommand("insertParagraph");
          else if (el instanceof HTMLInputElement && el.form && !/^(button|submit|reset|checkbox|radio)$/.test(el.type)) el.form.requestSubmit();
          else if (el.matches("a[href],button,summary,input[type=submit],input[type=button],[role=button],[role=link]")) el.click();
        } else if (key === "Tab") focusNext(el, mods.shiftKey);
        else if (key === "Backspace") deleteBack(el);
        else if ((key === " " || key === "Space") && plain && el.matches("button,input[type=checkbox],input[type=radio],[role=button],[role=checkbox],[role=switch]")) el.click();
        else if ((key.length === 1 || key === "Space") && plain && (isInput || el.isContentEditable)) insertChar(el, key === "Space" ? " " : key);
        else if ((mods.ctrlKey || mods.metaKey) && key.toLowerCase() === "a" && isInput) el.select();
      }
    }
    keyEvent(el, "keyup", key, mods);
  }

  function scrollable(el, dx, dy) {
    for (var n = el; n && n !== document.body && n !== document.documentElement; n = n.parentElement) {
      var s = getComputedStyle(n);
      var canY = dy && /(auto|scroll|overlay)/.test(s.overflowY) && n.scrollHeight > n.clientHeight;
      var canX = dx && /(auto|scroll|overlay)/.test(s.overflowX) && n.scrollWidth > n.clientWidth;
      if (canY || canX) return n;
    }
    return null;
  }

  function fileFrom(spec) {
    var bin = atob(spec.base64);
    var bytes = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    return new File([bytes], spec.name, { type: spec.type || "application/octet-stream" });
  }
  function setFiles(el, files) {
    var input = el instanceof HTMLInputElement && el.type === "file" ? el
      : (el.control && el.control.type === "file" ? el.control : el.querySelector && el.querySelector("input[type=file]"));
    if (!input) {
      var near = el.parentElement;
      for (var d = 0; near && d < 4 && !input; d++, near = near.parentElement) input = near.querySelector("input[type=file]");
    }
    if (!input) throw new Error("No input[type=file] found for " + cssPath(el));
    var dt = new DataTransfer();
    files.forEach(function (f) { dt.items.add(f); });
    input.files = dt.files;
    fire(input, "input"); fire(input, "change");
    return input;
  }

  function hex(color) {
    if (!color || color === "transparent") return "transparent";
    var m = String(color).match(/rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)/i);
    if (!m) return color;
    var a = m[4] != null ? Number(m[4]) : 1;
    if (a === 0) return "transparent";
    var h = "#" + [m[1], m[2], m[3]].map(function (n) { return Math.max(0, Math.min(255, Math.round(Number(n)))).toString(16).padStart(2, "0"); }).join("");
    return a < 1 ? h + Math.round(a * 255).toString(16).padStart(2, "0") : h;
  }
  function px(v) { var n = parseFloat(v); return isFinite(n) ? n : 0; }
  function box(s, p) { return { top: px(s[p + "Top"]), right: px(s[p + "Right"]), bottom: px(s[p + "Bottom"]), left: px(s[p + "Left"]) }; }
  function domSnapshot(args) {
    var max = Math.min(Math.max(Number(args.maxNodes) || 120, 1), 300);
    var sx = scrollX, sy = scrollY, nodes = [];
    var all = document.body ? document.body.querySelectorAll("*") : [];
    for (var i = 0; i < all.length && nodes.length < max; i++) {
      var el = all[i];
      var tag = el.tagName.toLowerCase();
      if (/^(script|style|noscript|meta|link|head|template)$/.test(tag)) continue;
      var s = getComputedStyle(el);
      if (s.display === "none" || s.visibility === "hidden" || Number(s.opacity) === 0) continue;
      var r = el.getBoundingClientRect();
      if (r.width < 4 && r.height < 4) continue;
      var text = norm(el.innerText);
      var bw = Math.max(px(s.borderTopWidth), px(s.borderRightWidth), px(s.borderBottomWidth), px(s.borderLeftWidth));
      var bg = hex(s.backgroundColor);
      var interactive = /^(button|a|input|textarea|select|img|svg|label)$/.test(tag) || el.getAttribute("role") === "button" || el.hasAttribute("tabindex");
      if (!((text && text.length < 200) || interactive || bg !== "transparent" || bw > 0)) continue;
      nodes.push({
        uid: "n" + nodes.length, tag: tag, role: el.getAttribute("role") || "", selector: cssPath(el), textPreview: text.slice(0, 40),
        rect: { x: Math.round(r.left + sx), y: Math.round(r.top + sy), w: Math.round(r.width), h: Math.round(r.height), viewportX: Math.round(r.left), viewportY: Math.round(r.top) },
        styles: {
          color: hex(s.color), backgroundColor: bg, fontSize: px(s.fontSize),
          lineHeight: s.lineHeight === "normal" ? null : px(s.lineHeight), fontWeight: s.fontWeight, opacity: Number(s.opacity),
          borderRadius: s.borderRadius, border: { width: bw, color: hex(s.borderTopColor), style: s.borderTopStyle || "none" },
          margin: box(s, "margin"), padding: box(s, "padding"),
        },
        state: { disabled: !!el.disabled, ariaDisabled: el.getAttribute("aria-disabled") },
        spacing: { gapBelow: null, gapBelowUid: null, gapRight: null, gapRightUid: null },
      });
    }
    function gaps(axis, size, cross, crossSize, key) {
      var sorted = nodes.slice().sort(function (a, b) { return a.rect[axis] - b.rect[axis] || a.rect[cross] - b.rect[cross]; });
      sorted.forEach(function (cur, i) {
        for (var j = i + 1; j < sorted.length; j++) {
          var n = sorted[j];
          var overlap = Math.min(cur.rect[cross] + cur.rect[crossSize], n.rect[cross] + n.rect[crossSize]) - Math.max(cur.rect[cross], n.rect[cross]);
          if (overlap > Math.min(cur.rect[crossSize], n.rect[crossSize]) * 0.3) {
            cur.spacing[key] = Math.round(n.rect[axis] - (cur.rect[axis] + cur.rect[size]));
            cur.spacing[key + "Uid"] = n.uid;
            break;
          }
        }
      });
    }
    gaps("y", "h", "x", "w", "gapBelow");
    gaps("x", "w", "y", "h", "gapRight");
    return { url: location.href, title: document.title, viewport: viewport(), nodeCount: nodes.length, nodes: nodes };
  }
  function viewport() {
    var d = document.documentElement;
    return {
      width: innerWidth, height: innerHeight, offsetWidth: d.offsetWidth, devicePixelRatio: devicePixelRatio || 1,
      scrollX: scrollX, scrollY: scrollY,
      documentWidth: Math.max(d.scrollWidth, d.offsetWidth), documentHeight: Math.max(d.scrollHeight, d.offsetHeight),
    };
  }

  function network(args) {
    var net = global.__multaraNet || { list: [], lastAt: 0 };
    var list = net.list.slice();
    var seen = new Set(list.map(function (e) { return e.url; }));
    var origin = performance.timeOrigin || (Date.now() - performance.now());
    performance.getEntriesByType("navigation").concat(performance.getEntriesByType("resource")).forEach(function (e) {
      var kind = e.entryType === "navigation" ? "document" : e.initiatorType;
      if (kind === "fetch" || kind === "xmlhttprequest") { if (seen.has(e.name)) return; kind = kind === "fetch" ? "fetch" : "xhr"; }
      if (kind === "img") kind = "image";
      if (kind === "link" || kind === "css") kind = "stylesheet";
      list.push({ kind: kind, method: "GET", url: e.name, status: e.responseStatus || 0, capturedAt: Math.round(origin + e.startTime), durationMs: Math.round(e.duration), transferSize: e.transferSize || 0 });
    });
    list.sort(function (a, b) { return a.capturedAt - b.capturedAt; });
    list = list.filter(function (e) {
      if (args.urlPattern && e.url.indexOf(args.urlPattern) === -1) return false;
      if (args.method && e.method !== String(args.method).toUpperCase()) return false;
      if (args.kind && e.kind !== args.kind) return false;
      if (args.sinceMs && e.capturedAt < Number(args.sinceMs)) return false;
      return true;
    });
    var limit = Math.min(Math.max(Number(args.limit) || 50, 1), 300);
    var out = list.slice(-limit).map(function (e) {
      var copy = Object.assign({}, e);
      if (args.includeBody === false) { delete copy.requestBody; delete copy.responseBody; }
      return copy;
    });
    return { total: list.length, count: out.length, lastAt: net.lastAt, requests: out };
  }

  var methods = {
    info: function () { return { url: location.href, title: document.title, readyState: document.readyState }; },
    viewport: viewport,
    snapshot: snapshot,
    domSnapshot: domSnapshot,
    click: async function (a) {
      var p = point(a);
      var info = describe(p.el);
      clickAt(p, a.button || "left", Math.max(1, Number(a.clickCount) || 1));
      await sleep(50);
      return Object.assign(info, { url: location.href });
    },
    hover: async function (a) {
      var p = point(a);
      hoverAt(p);
      await sleep(50);
      return describe(p.el);
    },
    fill: async function (a) {
      var el = fillOne(resolve(a), a.value);
      await sleep(20);
      return Object.assign(describe(el), { value: valueOf(el) });
    },
    fillForm: async function (a) {
      if (!Array.isArray(a.fields) || !a.fields.length) throw new Error("--fields must be a non-empty JSON array");
      var results = [];
      for (var i = 0; i < a.fields.length; i++) {
        var f = a.fields[i] || {};
        var el = fillOne(resolve(f), f.value);
        results.push({ index: i, selector: cssPath(el), value: valueOf(el) });
        await sleep(20);
      }
      return { count: results.length, results: results };
    },
    type: async function (a) {
      var el = editable(resolve({ ref: a.ref, selector: a.selector }));
      reveal(el);
      el.focus({ preventScroll: true });
      if (a.clear !== false) fillOne(el, "");
      var delay = a.delay == null ? 20 : Math.max(0, Number(a.delay));
      var chars = Array.from(String(a.text == null ? "" : a.text));
      for (var i = 0; i < chars.length; i++) {
        var ch = chars[i];
        if (keyEvent(el, "keydown", ch) && keyEvent(el, "keypress", ch)) insertChar(el, ch);
        keyEvent(el, "keyup", ch);
        if (delay) await sleep(delay);
      }
      fire(el, "change");
      return Object.assign(describe(el), { value: valueOf(el) });
    },
    pressKey: async function (a) {
      var key = String(a.key || "");
      if (!key) throw new Error("--key is required");
      var mods = { ctrlKey: !!a.ctrlKey, metaKey: !!a.metaKey, altKey: !!a.altKey, shiftKey: !!a.shiftKey };
      var parts = key.length > 1 ? key.split("+") : [key];
      if (parts.length > 1 && parts[parts.length - 1]) {
        key = parts.pop();
        parts.forEach(function (m) {
          m = m.toLowerCase();
          if (m === "ctrl" || m === "control") mods.ctrlKey = true;
          else if (m === "meta" || m === "cmd" || m === "command") mods.metaKey = true;
          else if (m === "alt" || m === "option") mods.altKey = true;
          else if (m === "shift") mods.shiftKey = true;
        });
      }
      var el = hasTarget(a) ? resolve(a) : (document.activeElement || document.body);
      if (hasTarget(a) && el.focus) el.focus({ preventScroll: true });
      press(el, key, mods);
      await sleep(30);
      return { key: key, selector: cssPath(el), url: location.href };
    },
    scroll: async function (a) {
      var target = hasTarget(a) ? resolve(a) : null;
      if (target && a.x == null && a.y == null) {
        target.scrollIntoView({ block: a.block || "center", inline: "nearest", behavior: "instant" });
        await sleep(30);
        return describe(target);
      }
      var dx = Number(a.x) || 0, dy = a.y == null ? (a.x == null ? 400 : 0) : Number(a.y);
      var r = target ? target.getBoundingClientRect() : null;
      var x = r ? r.x + r.width / 2 : innerWidth / 2, y = r ? r.y + r.height / 2 : innerHeight / 2;
      var at = target || document.elementFromPoint(x, y) || document.body;
      var allowed = at.dispatchEvent(new WheelEvent("wheel", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, deltaX: dx, deltaY: dy }));
      var scroller = scrollable(at, dx, dy);
      if (allowed) (scroller || window).scrollBy({ left: dx, top: dy, behavior: "instant" });
      await sleep(30);
      return scroller
        ? { selector: cssPath(scroller), scrollX: Math.round(scroller.scrollLeft), scrollY: Math.round(scroller.scrollTop) }
        : { scrollX: Math.round(scrollX), scrollY: Math.round(scrollY) };
    },
    drag: async function (a) {
      var from = point({ ref: a.fromRef, selector: a.fromSelector, text: a.fromText, x: a.fromX, y: a.fromY });
      var to;
      if (a.toRef || a.toSelector || a.toText) {
        var t = resolve({ ref: a.toRef, selector: a.toSelector, text: a.toText });
        var r = t.getBoundingClientRect();
        to = { el: t, x: r.x + r.width / 2, y: r.y + r.height / 2 };
      } else if (a.toX != null && a.toY != null) {
        to = { el: document.elementFromPoint(Number(a.toX), Number(a.toY)) || document.body, x: Number(a.toX), y: Number(a.toY) };
      } else throw new Error("Pass a --to-* target");
      var steps = Math.min(Math.max(Number(a.steps) || 8, 1), 100);
      var html5 = from.el.closest && from.el.closest("[draggable=true]");
      var dt = html5 && typeof DataTransfer === "function" ? new DataTransfer() : null;
      function dragEv(el, type, x, y) {
        var ev = new DragEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, dataTransfer: dt });
        if (!ev.dataTransfer) Object.defineProperty(ev, "dataTransfer", { value: dt });
        return el.dispatchEvent(ev);
      }
      hoverAt(from);
      mouse(from.el, "pointerdown", from.x, from.y, { button: 0, buttons: 1 });
      mouse(from.el, "mousedown", from.x, from.y, { button: 0, buttons: 1 });
      if (dt) dragEv(html5, "dragstart", from.x, from.y);
      var over = from.el;
      for (var i = 1; i <= steps; i++) {
        var x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps;
        var cur = document.elementFromPoint(x, y) || to.el;
        mouse(cur, "pointermove", x, y, { buttons: 1 });
        mouse(cur, "mousemove", x, y, { buttons: 1 });
        if (dt) {
          if (cur !== over) { dragEv(over, "dragleave", x, y); dragEv(cur, "dragenter", x, y); }
          dragEv(cur, "dragover", x, y);
        }
        over = cur;
        await sleep(16);
      }
      if (dt) { dragEv(to.el, "dragover", to.x, to.y); dragEv(to.el, "drop", to.x, to.y); dragEv(html5, "dragend", to.x, to.y); }
      mouse(to.el, "pointerup", to.x, to.y, { button: 0, buttons: 0 });
      mouse(to.el, "mouseup", to.x, to.y, { button: 0, buttons: 0 });
      await sleep(30);
      return { from: { x: Math.round(from.x), y: Math.round(from.y) }, to: { x: Math.round(to.x), y: Math.round(to.y) } };
    },
    upload: function (a) {
      var el = hasTarget(a) ? resolve(a) : document.querySelector("input[type=file]");
      if (!el) throw new Error("No input[type=file] on this page");
      var files = (a.files || []).map(fileFrom);
      var input = setFiles(el, files);
      return { selector: cssPath(input), files: files.map(function (f) { return { name: f.name, size: f.size, type: f.type }; }) };
    },
    console: function (a) {
      var list = (global.__multaraConsoleLogs || []).slice();
      if (a.level) list = list.filter(function (e) { return e.level === a.level; });
      var limit = Math.min(Math.max(Number(a.limit) || 80, 1), 500);
      list = list.slice(-limit).map(function (e) { return { level: e.level, ts: e.ts, text: String(e.message || "").slice(0, 2000) }; });
      if (a.clear && global.__multaraConsoleLogs) global.__multaraConsoleLogs.length = 0;
      return { count: list.length, logs: list };
    },
    network: network,
    check: function (a) {
      if (a.kind === "selector") return { ok: !!document.querySelector(a.selector) };
      if (a.kind === "ref") { var el = refs.get(String(a.ref)); return { ok: !!(el && el.isConnected && isVisible(el)) }; }
      if (a.kind === "text") return { ok: !!findByText(a.text) };
      if (a.kind === "url") return { ok: location.href.indexOf(a.url) !== -1, url: location.href };
      var net = global.__multaraNet || { list: [], lastAt: 0 };
      var now = Date.now();
      var busy = net.list.some(function (e) { return !e.status && !e.error && !e.durationMs && now - e.capturedAt < 5000; });
      return { ok: document.readyState === "complete" && !busy && now - net.lastAt >= (Number(a.quietMs) || 500) };
    },
    dialogs: function (a) {
      var d = global.__multaraDialogs;
      if (!d) return { dialogs: [] };
      if (a.policy) d.policy = a.policy;
      var list = d.list.slice();
      if (a.clear) d.list.length = 0;
      return { policy: d.policy, dialogs: list };
    },
    automation: function () { installAutomation(); return true; },
    shotPrepare: function () {
      var d = document.documentElement;
      shot.saved = { x: scrollX, y: scrollY, behavior: d.style.scrollBehavior, hidden: [] };
      d.style.scrollBehavior = "auto";
      return viewport();
    },
    shotScroll: function (a) {
      window.scrollTo(0, a.y);
      if (a.hideFixed && !shot.saved.hid) {
        shot.saved.hid = true;
        var all = document.body ? document.body.querySelectorAll("*") : [];
        for (var i = 0; i < all.length; i++) {
          var pos = getComputedStyle(all[i]).position;
          if (pos === "fixed" || pos === "sticky") {
            shot.saved.hidden.push([all[i], all[i].style.getPropertyValue("visibility"), all[i].style.getPropertyPriority("visibility")]);
            all[i].style.setProperty("visibility", "hidden", "important");
          }
        }
      }
      return { y: scrollY };
    },
    shotRestore: function () {
      var s = shot.saved;
      if (!s) return true;
      s.hidden.forEach(function (h) { if (h[1]) h[0].style.setProperty("visibility", h[1], h[2]); else h[0].style.removeProperty("visibility"); });
      window.scrollTo(s.x, s.y);
      document.documentElement.style.scrollBehavior = s.behavior;
      shot.saved = null;
      return true;
    },
    shotTile: async function (a) {
      var img = new Image();
      await new Promise(function (res, rej) { img.onload = res; img.onerror = function () { rej(new Error("tile decode failed")); }; img.src = "data:image/png;base64," + a.png; });
      if (!shot.canvas) {
        var scale = img.naturalWidth / innerWidth;
        shot.scale = scale;
        shot.canvas = document.createElement("canvas");
        shot.canvas.width = img.naturalWidth;
        shot.canvas.height = Math.round(a.total * scale);
      }
      shot.canvas.getContext("2d").drawImage(img, 0, Math.round(a.y * shot.scale));
      return true;
    },
    shotFinish: function () {
      var c = shot.canvas;
      shot.canvas = null;
      return c ? c.toDataURL("image/png").split(",")[1] : "";
    },
  };
  var shot = { saved: null, canvas: null, scale: 1 };

  function installAutomation() {
    if (global.Automation) return;
    function AutomationError(message) { var e = new Error(message); e.name = "AutomationError"; return e; }
    function $(s, root) { return !s ? null : typeof s === "string" ? (root || document).querySelector(s) : s; }
    function $$(s, root) { return (root || document).querySelectorAll(s); }
    async function waitFor(s, timeout) {
      var end = Date.now() + (timeout == null ? 3000 : timeout);
      for (;;) { var el = $(s); if (el) return el; if (Date.now() > end) return null; await sleep(50); }
    }
    async function click(s) {
      var el = $(s); if (!el) return;
      reveal(el);
      var r = el.getBoundingClientRect();
      clickAt({ el: el, x: r.x + r.width / 2, y: r.y + r.height / 2 }, "left", 1);
      await sleep(50);
    }
    async function setValue(s, v) { var el = $(s); if (!el) return; fillOne(el, v); await sleep(50); }
    async function uploadFile(s, o) {
      o = o || {};
      var el = $(s); if (!el || !o.dataUrl) return;
      var m = String(o.dataUrl).match(/^data:([^;,]+)?(;base64)?,(.*)$/);
      if (!m) throw AutomationError("uploadFile: invalid dataUrl");
      var type = m[1] || o.type || "image/png";
      var b64 = m[2] ? m[3] : btoa(decodeURIComponent(m[3]));
      var ext = type === "application/pdf" ? "pdf" : type === "image/jpeg" ? "jpg" : "png";
      setFiles(el, [fileFrom({ name: o.name || "test." + ext, type: type, base64: b64 })]);
      await sleep(50);
    }
    function getText(s) { var el = $(s); if (!el) throw AutomationError("getText: element not found"); return norm(el.innerText != null ? el.innerText : el.textContent); }
    async function assertVisible(s, timeout) {
      var el = await waitFor(s, timeout);
      if (!el) throw AutomationError("assertVisible timeout: " + s);
      if (!isVisible(el)) throw AutomationError("assertVisible not visible: " + s);
      return el;
    }
    global.Automation = {
      sleep: function (ms) { return sleep(ms == null ? 50 : ms); },
      $: $, $$: $$, waitFor: waitFor, click: click, setValue: setValue, uploadFile: uploadFile,
      AutomationError: AutomationError, getText: getText, isVisible: function (s) { return isVisible($(s)); }, assertVisible: assertVisible,
      getValue: function (s) { var el = $(s); if (!el) throw AutomationError("getValue: element not found"); return el.value == null ? "" : el.value; },
      assertText: async function (s, text, o) {
        o = o || {};
        await assertVisible(s, o.timeout);
        var actual = getText(s), want = String(text);
        if (o.contains ? actual.indexOf(want) === -1 : actual !== want) throw AutomationError('assertText failed: expected "' + want + '", got "' + actual + '"');
        return actual;
      },
      clickAll: async function (s, o) {
        o = o || {};
        var list = typeof s === "string" ? Array.from($$(s, o.root)) : Array.isArray(s) ? s : [s];
        for (var i = 0; i < list.length; i++) { await click(list[i]); await sleep(o.delay == null ? 50 : o.delay); }
      },
      clickByText: async function (text, o) {
        o = o || {};
        var end = Date.now() + (o.timeout == null ? 3000 : o.timeout);
        var fix = function (v) { v = norm(v); return o.caseSensitive === false ? v.toLowerCase() : v; };
        var want = fix(text);
        for (;;) {
          var found = Array.from((o.root || document).querySelectorAll(o.selector || "*")).filter(function (el) {
            var cur = fix(el.innerText != null ? el.innerText : el.textContent);
            if (!cur || (o.visibleOnly && !isVisible(el))) return false;
            return o.contains ? cur.indexOf(want) !== -1 : cur === want;
          });
          if (found.length) {
            var idx = o.index || 0;
            var pick = idx < 0 ? found[found.length + idx] : found[idx];
            if (!pick) return null;
            await click(pick); return pick;
          }
          if (Date.now() > end) return null;
          await sleep(50);
        }
      },
      triggerFocus: async function (s) {
        var el = $(s); if (!el) return;
        el.dispatchEvent(new FocusEvent("focus", { bubbles: true }));
        el.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
        await sleep(50);
      },
      setValues: async function (target, value, o) {
        o = o || {};
        if (typeof target !== "string") {
          var delay = (value && value.delay != null) ? value.delay : 50;
          for (var k of Object.keys(target)) { await setValue(k, target[k]); await sleep(delay); }
          return;
        }
        var words = [].concat(o.filterTexts || [], o.filterText || []).map(String).filter(Boolean);
        var list = Array.from($$(target));
        if (words.length) {
          list = list.filter(function (c) {
            var t = c.innerText || c.textContent || "";
            var has = function (w) { return t.indexOf(w) !== -1; };
            return o.filterMode === "every" ? words.every(has) : words.some(has);
          }).flatMap(function (c) { return Array.from(c.querySelectorAll(o.target || "input")); });
        }
        for (var i = 0; i < list.length; i++) {
          var v = Array.isArray(value) ? value[i] : value;
          if (v === undefined) continue;
          await setValue(list[i], v);
          await sleep(o.delay == null ? 50 : o.delay);
        }
      },
      uploadFiles: async function (s, o) {
        var list = typeof s === "string" ? Array.from($$(s)) : s && s.length != null ? Array.from(s) : [s];
        for (var el of list) if (el && el.type === "file") await uploadFile(el, o);
      },
      selectOption: async function (trigger, o) {
        o = o || {};
        await click(trigger);
        if (!o.optionSelector) return;
        await waitFor(o.optionSelector);
        var list = Array.from($$(o.optionSelector));
        var idx = o.index || 0;
        var pick = o.text != null ? list.find(function (el) { return norm(el.innerText) === norm(o.text); }) : list[idx < 0 ? list.length + idx : idx];
        if (pick) await click(pick);
      },
    };
  }

  function serialize(value) {
    var seen = new WeakSet();
    var out = JSON.stringify(value === undefined ? null : value, function (k, v) {
      if (typeof v === "bigint") return String(v);
      if (v instanceof Element) return describe(v);
      if (v instanceof NodeList || v instanceof HTMLCollection) return Array.from(v);
      if (v instanceof Error) return { name: v.name, message: v.message };
      if (v && typeof v === "object") {
        if (seen.has(v)) return "[circular]";
        seen.add(v);
      }
      return v;
    });
    return out === undefined ? null : JSON.parse(out);
  }

  function start(id, fn) {
    jobs[id] = { done: false };
    Promise.resolve().then(fn).then(function (value) {
      jobs[id] = { done: true, ok: true, value: serialize(value) };
    }).catch(function (err) {
      jobs[id] = { done: true, ok: false, error: String(err && err.message || err), name: err && err.name || "Error" };
    });
    return id;
  }

  global.__multaraBrowser = {
    start: start,
    call: function (id, method, args) {
      return start(id, function () {
        if (!methods[method]) throw new Error("Unknown method " + method);
        return methods[method](args || {});
      });
    },
    poll: function (id) {
      var job = jobs[id];
      if (!job) return JSON.stringify({ missing: true });
      if (job.done) delete jobs[id];
      return JSON.stringify(job);
    },
  };
})(window);
