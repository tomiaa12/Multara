// @vitest-environment node
import { describe, expect, test } from "vitest";
import type { TerminalTab } from "../components/workbench/TerminalPanel.vue";
import {
  allowTerminalFocus,
  consumeTerminalFocus,
  keepFocusOnTerminalReveal,
  releaseTerminalFocus,
  resolveTerminalRevealTab,
  terminalRevealKeepsFocus,
} from "./terminal-reveal";

function tab(partial: Partial<TerminalTab> & Pick<TerminalTab, "id" | "workspaceId">): TerminalTab {
  return {
    title: "终端",
    cwd: "/repo",
    live: true,
    pending: false,
    message: "",
    groupId: partial.id,
    ...partial,
  };
}

describe("resolveTerminalRevealTab", () => {
  const workspaces = new Set(["ws-a"]);

  test("returns undefined when reveal has no matching session", () => {
    expect(
      resolveTerminalRevealTab([], workspaces, { workspaceId: "ws-a", terminalId: "t-missing" }),
    ).toBeUndefined();
  });

  test("resolves by terminal id in visible workspace", () => {
    const hit = tab({ id: "t1", workspaceId: "ws-a" });
    expect(
      resolveTerminalRevealTab([hit], workspaces, { terminalId: "t1" }),
    ).toBe(hit);
  });

  test("ignores sessions outside visible workspaces", () => {
    const other = tab({ id: "t2", workspaceId: "ws-other" });
    expect(
      resolveTerminalRevealTab([other], workspaces, { terminalId: "t2" }),
    ).toBeUndefined();
  });

  test("falls back to live workspace terminal when only workspaceId is set", () => {
    const live = tab({ id: "t-live", workspaceId: "ws-a" });
    const offline = tab({ id: "t-off", workspaceId: "ws-a", live: false });
    expect(
      resolveTerminalRevealTab([offline, live], workspaces, { workspaceId: "ws-a" }),
    ).toBe(live);
  });
});

describe("terminal reveal focus", () => {
  test("AI reveal keeps the current focus until the user opens a terminal", () => {
    allowTerminalFocus();
    expect(terminalRevealKeepsFocus()).toBe(false);
    keepFocusOnTerminalReveal();
    expect(terminalRevealKeepsFocus()).toBe(true);
    expect(consumeTerminalFocus()).toBe(false);
    allowTerminalFocus();
    expect(terminalRevealKeepsFocus()).toBe(false);
    expect(consumeTerminalFocus()).toBe(true);
    expect(consumeTerminalFocus()).toBe(false);
  });

  test("returning to the composer drops an unused terminal focus request", () => {
    allowTerminalFocus();
    releaseTerminalFocus();
    expect(consumeTerminalFocus()).toBe(false);
  });
});