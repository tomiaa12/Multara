// @vitest-environment node
import { describe, expect, test, vi } from "vitest";
import { handleBrowserTabCtl, type BrowserTabHost } from "./surface-ctl";

function host() {
  const tabs = [{ tabId: "a", url: "https://a.test", active: true }];
  const value: BrowserTabHost = {
    list: () => tabs,
    open: vi.fn((url: string, tabId?: string) => {
      if (tabId) return tabId;
      tabs.push({ tabId: "b", url, active: true });
      return "b";
    }),
    select: vi.fn(),
    close: vi.fn(),
  };
  return value;
}

describe("handleBrowserTabCtl", () => {
  test("ignores other surface methods", async () => {
    expect(await handleBrowserTabCtl({ requestId: "1", method: "list" }, host())).toBeNull();
  });

  test("opens, selects and closes tabs", async () => {
    const tabs = host();
    expect(await handleBrowserTabCtl({ requestId: "1", method: "browser-tab-open", url: "https://b.test" }, tabs))
      .toEqual({ ok: true, value: { tabId: "b" } });
    await handleBrowserTabCtl({ requestId: "2", method: "browser-tab-select", tabId: "a" }, tabs);
    expect(tabs.select).toHaveBeenCalledWith("a");
    await handleBrowserTabCtl({ requestId: "3", method: "browser-tab-close", tabId: "b" }, tabs);
    expect(tabs.close).toHaveBeenCalledWith("b");
  });

  test("rejects unknown tabs", async () => {
    const result = await handleBrowserTabCtl({ requestId: "1", method: "browser-tab-select", tabId: "z" }, host());
    expect(result).toMatchObject({ ok: false, reason: "not_found" });
  });
});
