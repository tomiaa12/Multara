// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { canReadClipboard, copyText } from "./clipboard";

function stubClipboard(value: Partial<Clipboard> | undefined) {
  Object.defineProperty(navigator, "clipboard", { value, configurable: true });
}

describe("copyText", () => {
  afterEach(() => {
    stubClipboard(undefined);
    vi.restoreAllMocks();
  });

  it("有 Clipboard API 时直接写入", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    stubClipboard({ writeText });
    await copyText("hello");
    expect(writeText).toHaveBeenCalledWith("hello");
  });

  it("没有 Clipboard API 时走 textarea + execCommand，并清理节点", async () => {
    stubClipboard(undefined);
    const exec = vi.fn().mockReturnValue(true);
    Object.defineProperty(document, "execCommand", { value: exec, configurable: true });
    await copyText("fallback");
    expect(exec).toHaveBeenCalledWith("copy");
    expect(document.querySelector("textarea")).toBeNull();
  });

  it("Clipboard API 被拒时降级", async () => {
    stubClipboard({ writeText: vi.fn().mockRejectedValue(new Error("denied")) });
    const exec = vi.fn().mockReturnValue(true);
    Object.defineProperty(document, "execCommand", { value: exec, configurable: true });
    await copyText("x");
    expect(exec).toHaveBeenCalledWith("copy");
  });

  it("降级也失败时抛错", async () => {
    stubClipboard(undefined);
    Object.defineProperty(document, "execCommand", { value: vi.fn().mockReturnValue(false), configurable: true });
    await expect(copyText("x")).rejects.toThrow();
  });

  it("canReadClipboard 反映 readText 是否可用", () => {
    stubClipboard(undefined);
    expect(canReadClipboard()).toBe(false);
    stubClipboard({ readText: vi.fn() });
    expect(canReadClipboard()).toBe(true);
  });
});
