/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import { e2eVitePlugin } from "./scripts/e2e-vite-plugin.ts";
import { devInvokeVitePlugin } from "./scripts/dev-invoke-vite-plugin.ts";
import { testingMapVitePlugin } from "./scripts/testing-map-vite-plugin.ts";

const host = process.env.TAURI_DEV_HOST;
/** 开发桥无鉴权：默认只监听本机，显式 MULTARA_DEV_LAN=1 才放开到局域网 */
const devListenHost = process.env.MULTARA_DEV_LAN === "1" ? "0.0.0.0" : "127.0.0.1";

/**
 * 大依赖各自成 chunk：入口不再是单个巨型文件，改业务代码时这些 chunk 的缓存也不失效。
 * mermaid 不在这里：它本来就是动态导入并自动拆分，强行合并会和入口共享依赖而被预加载。
 */
const VENDOR_CHUNKS: Array<[chunk: string, packages: string[]]> = [
  ["monaco", ["monaco-editor", "@guolao/vue-monaco-editor"]],
  ["xterm", ["@xterm/"]],
  ["highlight", ["highlight.js"]],
  ["dicebear", ["@dicebear/"]],
  ["markdown", ["marked", "dompurify"]],
];

function vendorChunk(id: string) {
  const path = id.split("node_modules/").at(-1);
  if (!path || path === id) return undefined;
  return VENDOR_CHUNKS.find(([, packages]) =>
    packages.some((name) => path.startsWith(name.endsWith("/") ? name : `${name}/`)),
  )?.[0];
}

const browserDev = process.env.MULTARA_BROWSER_DEV === "1";
const mockDev = process.env.MULTARA_MOCK === "1";

export default defineConfig({
  // 生产包里 Monaco worker 若写成 /assets/*.js，自定义协议的 WebView 会加载失败，语法颜色和 diff 都不会出来。
  base: "./",
  plugins: [vue(), e2eVitePlugin(), devInvokeVitePlugin(), testingMapVitePlugin()],
  define: {
    "import.meta.env.MULTARA_BROWSER_DEV": JSON.stringify(browserDev),
    "import.meta.env.MULTARA_MOCK": JSON.stringify(mockDev),
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || devListenHost,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    rollupOptions: {
      // Rolldown 拆块后默认不保证模块执行顺序；Monaco 靠副作用注册颜色和贡献，乱序会让菜单透明、编辑器层叠错乱。
      output: { manualChunks: vendorChunk, strictExecutionOrder: true },
    },
  },
  test: {
    include: ["src/**/*.test.ts"],
    environment: "node",
    exclude: ["src/e2e/**"],
  },
});
