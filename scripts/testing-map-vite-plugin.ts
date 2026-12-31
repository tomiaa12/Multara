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

export function testingMapVitePlugin(): Plugin {
  return {
    name: "multara-testing-map",
    configureServer(server) {
      server.middlewares.use(`/${framePath}`, (_request, response) => {
        response.setHeader("Content-Type", "text/html; charset=utf-8");
        response.setHeader("Cache-Control", "no-cache");
        response.end(renderFrame());
      });
    },
    generateBundle() {
      this.emitFile({ type: "asset", fileName: framePath, source: renderFrame() });
    },
  };
}
