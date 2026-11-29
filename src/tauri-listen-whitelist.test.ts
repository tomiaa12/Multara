// @vitest-environment node
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { describe, expect, it } from "vitest";

/**
 * 事件统一走 onAppEvent / onLocalEvent，网页设备才能收到主机推送。
 * 只有事件路由本身和尚未迁移的远程页可以直接 listen。
 */
const ALLOWED = [
  "dev/dev-events.ts",
  "services/remote-invoke.ts",
  "dev/invokeWorker.ts",
  "App.vue",
];
const ALLOWED_PREFIXES = ["views/remote/"];

const SRC = join(__dirname);
const SOURCE_FILE = /\.(ts|vue)$/;
const LISTEN_IMPORT = /import\s+(?!type\b)\{[^}]*\blisten\b[^}]*\}\s+from\s+["']@tauri-apps\/api\/event["']/;

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return walk(path);
    return SOURCE_FILE.test(name) && !name.endsWith(".test.ts") ? [path] : [];
  });
}

describe("@tauri-apps/api/event listen 白名单", () => {
  it("只有事件路由与白名单文件直接 listen", () => {
    const offenders = walk(SRC)
      .map((path) => relative(SRC, path).split(sep).join("/"))
      .filter((file) => !ALLOWED.includes(file) && !ALLOWED_PREFIXES.some((prefix) => file.startsWith(prefix)))
      .filter((file) => LISTEN_IMPORT.test(readFileSync(join(SRC, file), "utf8")));
    expect(offenders).toEqual([]);
  });
});
