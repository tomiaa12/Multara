// @vitest-environment node
import { describe, expect, it } from "vitest";

/** 宽度断点只来自 ui/viewport.ts，CSS 用 :root[data-size=...]；pointer / hover / prefers-* 不算断点 */
const WIDTH_MEDIA = /@media[^{]*\bwidth\b/;
// tsconfig 不带 node 类型（避免 setTimeout 等全局类型被污染），这里只声明用到的那一个函数
type FsModule = { readFileSync(path: URL, encoding: "utf8"): string };
const NODE_FS = "node:fs";
// Vitest 默认不处理 CSS，`?raw` 读到的是空串，只能用 glob 拿文件列表再读盘
const files = Object.keys(import.meta.glob("../**/*.{css,vue}"));

describe("响应式断点", () => {
  it("src 下的 CSS / Vue 不再写宽度 @media", async () => {
    const { readFileSync } = (await import(/* @vite-ignore */ NODE_FS)) as FsModule;
    const offenders = files
      .flatMap((file) =>
        readFileSync(new URL(file, import.meta.url), "utf8")
          .split(/\r?\n/)
          .flatMap((line, index) => (WIDTH_MEDIA.test(line) ? [`${file}:${index + 1}: ${line.trim()}`] : [])),
      );
    expect(files.length).toBeGreaterThan(0);
    expect(offenders).toEqual([]);
  });
});
