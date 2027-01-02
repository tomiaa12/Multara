import { readFileSync } from "node:fs";
import type { Plugin } from "vite";

const framePath = "testing-map/frame.html";

function renderFrame() {
  const read = (name: string) => readFileSync(new URL(`../public/testing-map/${name}`, import.meta.url), "utf8");
  // 沙盒 iframe 在桌面自定义协议下不能依赖相对资源。构建成单份 HTML，
  // Tauri 会为其中的内联脚本生成 CSP 哈希。
  return read("index.html")
    .replace('<link rel="stylesheet" href="style.css">', () => `<style>\n${read("style.css")}\n</style>`)
    .replace('<script src="app.js"></script>', () => `<script>\n${read("app.js")}\n</script>`);
}

function renderReplay() {
  const asset = (name: string) => readFileSync(new URL("../" + name, import.meta.url), "utf8");
  const dist = "vendor/rrweb/";
  const scripts = ["rrweb-replay-unpack.js", "rrweb-plugin-console-replay.js", "rrweb-player.js"]
    .map(name => `<script>
${asset(dist + name).replace(/<\/script/gi, "<\\/script")}
</script>`)
    .join("\n");
  return `<!doctype html><meta charset="utf-8"><meta name="referrer" content="no-referrer">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; frame-src 'self' about:; base-uri 'none'; form-action 'none'">
<style>${asset(dist + "rrweb.min.css")}
${asset(dist + "rrweb-player.css")}
body{margin:0;overflow:hidden;background:#141519;height:100vh;display:grid;place-items:center}
.rr-player{float:none;box-shadow:none}.rr-controller{box-sizing:border-box}
</style>
${scripts}
<script>${asset("public/testing-map/replay.js")}</script>`;
}

export function testingMapVitePlugin(): Plugin {
  const replayPath = "testing-map/replay.html";
  return {
    name: "multara-testing-map",
    configureServer(server) {
      server.middlewares.use(`/${replayPath}`, (_request, response) => {
        response.setHeader("Content-Type", "text/html; charset=utf-8");
        response.end(renderReplay());
      });
      server.middlewares.use(`/${framePath}`, (_request, response) => {
        response.setHeader("Content-Type", "text/html; charset=utf-8");
        response.setHeader("Cache-Control", "no-cache");
        response.end(renderFrame());
      });
    },
    generateBundle() {
      this.emitFile({ type: "asset", fileName: replayPath, source: renderReplay() });
      this.emitFile({ type: "asset", fileName: framePath, source: renderFrame() });
    },
  };
}
