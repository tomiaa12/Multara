// @vitest-environment node
import { afterEach, describe, expect, test, vi } from "vitest";
import {
  forgetPersistedTerminalOpen,
  readProjectTerminalOpen,
  writeProjectTerminalOpen,
} from "./terminal-layout";

const memory = new Map<string, string>();

function stubStorage() {
  vi.stubGlobal("localStorage", {
    get length() {
      return memory.size;
    },
    key: (index: number) => [...memory.keys()][index] ?? null,
    getItem: (key: string) => memory.get(key) ?? null,
    setItem: (key: string, value: string) => {
      memory.set(key, value);
    },
    removeItem: (key: string) => {
      memory.delete(key);
    },
  });
}

describe("terminal-layout", () => {
  afterEach(() => {
    memory.clear();
    vi.unstubAllGlobals();
  });

  test("remembers open state per project and surface in this session", () => {
    expect(readProjectTerminalOpen("workbench", "p1")).toBe(false);
    writeProjectTerminalOpen("workbench", "p1", true);
    writeProjectTerminalOpen("inbox", "p1", false);
    writeProjectTerminalOpen("workbench", "p2", false);

    expect(readProjectTerminalOpen("workbench", "p1")).toBe(true);
    expect(readProjectTerminalOpen("inbox", "p1")).toBe(false);
    expect(readProjectTerminalOpen("workbench", "p2")).toBe(false);
  });

  test("drops leftover localStorage flags instead of restoring them", () => {
    stubStorage();
    memory.set("multara.workbench.terminalOpen.p1", "1");
    memory.set("multara.inbox.terminalOpen.p1", "1");
    memory.set("multara.inbox.terminalOpen", "1");
    forgetPersistedTerminalOpen();
    expect(memory.size).toBe(0);
    expect(readProjectTerminalOpen("workbench", "fresh")).toBe(false);
    expect(readProjectTerminalOpen("inbox", "fresh")).toBe(false);
  });
});
