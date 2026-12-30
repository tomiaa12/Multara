(function () {
  if (window.__multaraNet) return;
  var cap = 200;
  var bodyCap = 8000;
  var net = (window.__multaraNet = { list: [], inflight: 0, lastAt: Date.now() });
  function clipBody(value) {
    if (value == null) return "";
    if (typeof value === "string") return value.length > bodyCap ? value.slice(0, bodyCap) + "…" : value;
    if (typeof URLSearchParams !== "undefined" && value instanceof URLSearchParams) return clipBody(value.toString());
    if (typeof FormData !== "undefined" && value instanceof FormData) {
      var parts = [];
      value.forEach(function (v, k) { parts.push(k + "=" + (typeof v === "string" ? v : "[file " + v.name + "]")); });
      return clipBody(parts.join("&"));
    }
    return "[binary]";
  }
  function textual(type) {
    return !type || /json|text|xml|javascript|urlencoded|graphql/i.test(type);
  }
  function begin(kind, method, url, body) {
    var href = String(url || "");
    try { href = new URL(href, location.href).href; } catch (e) {}
    var entry = {
      kind: kind,
      method: String(method || "GET").toUpperCase(),
      url: href,
      status: 0,
      capturedAt: Date.now(),
      durationMs: 0,
      requestBody: clipBody(body),
      responseBody: "",
    };
    net.list.push(entry);
    if (net.list.length > cap) net.list.splice(0, net.list.length - cap);
    net.inflight += 1;
    net.lastAt = Date.now();
    var done = false;
    return {
      entry: entry,
      end: function () {
        if (done) return;
        done = true;
        entry.durationMs = Date.now() - entry.capturedAt;
        net.inflight = Math.max(0, net.inflight - 1);
        net.lastAt = Date.now();
      },
    };
  }
  if (typeof window.fetch === "function") {
    var origFetch = window.fetch;
    window.fetch = function (input, init) {
      var track;
      try {
        var isReq = typeof Request !== "undefined" && input instanceof Request;
        track = begin("fetch", (init && init.method) || (isReq ? input.method : "GET"), isReq ? input.url : input, init && init.body);
      } catch (e) {
        return origFetch.apply(this, arguments);
      }
      var promise;
      try { promise = origFetch.apply(this, arguments); } catch (e) { track.entry.error = String(e); track.end(); throw e; }
      promise.then(function (res) {
        track.entry.status = res.status;
        var type = res.headers.get("content-type") || "";
        track.entry.contentType = type;
        track.end();
        if (textual(type) && !/event-stream/i.test(type)) {
          try { res.clone().text().then(function (t) { track.entry.responseBody = clipBody(t); }, function () {}); } catch (e) {}
        }
      }, function (err) {
        track.entry.error = String(err && err.message || err);
        track.end();
      });
      return promise;
    };
  }
  if (typeof XMLHttpRequest !== "undefined") {
    var open = XMLHttpRequest.prototype.open;
    var send = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function (method, url) {
      this.__multaraReq = { method: method, url: url };
      return open.apply(this, arguments);
    };
    XMLHttpRequest.prototype.send = function (body) {
      var xhr = this;
      var meta = xhr.__multaraReq;
      if (meta) {
        var track = begin("xhr", meta.method, meta.url, body);
        xhr.addEventListener("loadend", function () {
          try {
            track.entry.status = xhr.status;
            var type = xhr.getResponseHeader("content-type") || "";
            track.entry.contentType = type;
            if (textual(type)) {
              if (!xhr.responseType || xhr.responseType === "text") track.entry.responseBody = clipBody(xhr.responseText);
              else if (xhr.responseType === "json") track.entry.responseBody = clipBody(JSON.stringify(xhr.response));
            }
          } catch (e) {}
          track.end();
        });
      }
      return send.apply(this, arguments);
    };
  }

  var dialogs = (window.__multaraDialogs = { policy: null, list: [] });
  ["alert", "confirm", "prompt"].forEach(function (kind) {
    var orig = window[kind];
    window[kind] = function (message, fallback) {
      var policy = dialogs.policy;
      if (!policy) return orig.apply(window, arguments);
      var entry = { type: kind, message: String(message == null ? "" : message), ts: Date.now(), accepted: policy.accept };
      if (kind === "prompt") entry.defaultPrompt = fallback == null ? "" : String(fallback);
      dialogs.list.push(entry);
      if (dialogs.list.length > 50) dialogs.list.shift();
      if (kind === "alert") return undefined;
      if (kind === "confirm") return !!policy.accept;
      if (!policy.accept) return null;
      return policy.promptText != null ? String(policy.promptText) : entry.defaultPrompt;
    };
  });
})();
