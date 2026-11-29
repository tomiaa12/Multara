/**
 * 浏览器 DEV：起真实 Tauri 后端，但主窗口保持隐藏。
 * 打开 http://localhost:1420 即可；桌面 UI 请用 pnpm tauri:dev。
 */
process.env.MULTARA_BROWSER_DEV = "1";
process.argv.splice(2, process.argv.length, "dev");
console.log("Multara browser-dev: 窗口隐藏，请打开 http://localhost:1420/");
if (process.env.MULTARA_DEV_LAN === "1") {
  const bar = "!".repeat(64);
  console.warn(
    `\x1b[41m\x1b[97m${bar}\n`
      + "  MULTARA_DEV_LAN=1：开发桥监听 0.0.0.0:1420\n"
      + "  开发桥无鉴权，局域网内任何人可完全控制本机！只在可信网络里临时使用。\n"
      + `${bar}\x1b[0m`,
  );
}
await import("./with-cargo.mjs");
