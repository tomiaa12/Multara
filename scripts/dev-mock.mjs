/**
 * 只起网页，不连 Rust。数据来自 src/services/showcase-fixture.ts。
 * 打开 http://localhost:1420/ （端口被占用时改 MULTARA_MOCK_PORT）
 */
process.env.MULTARA_MOCK = "1";
delete process.env.MULTARA_BROWSER_DEV;

const { spawn } = await import("node:child_process");

const port = process.env.MULTARA_MOCK_PORT || "1420";
console.log(`Multara mock: 请打开 http://localhost:${port}/`);
const child = spawn("pnpm", ["exec", "vite", "--port", port, "--strictPort"], {
  stdio: "inherit",
  env: process.env,
  shell: true,
});
child.on("exit", (code) => process.exit(code ?? 0));
