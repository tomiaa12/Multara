import { expect, it } from "vitest";
import { BrowserViewManager } from "./browser-view-manager";

it("hides the outgoing tab before showing the new tab and preserves other panes", async () => {
  const manager = new BrowserViewManager();
  const events: string[] = [];
  const record = (name: string) => async () => { events.push(name); };
  const a = Symbol();
  manager.request(Symbol(), false, record("show B"));
  manager.request(a, false, record("stale A"));
  manager.request(Symbol(), false, record("resize C"));
  manager.request(a, true, record("hide A"));
  await manager.barrier(record("interact"));
  expect(events).toEqual(["hide A", "show B", "resize C", "interact"]);
});

it("finishes in-flight creation before destruction and drops stale updates", async () => {
  const manager = new BrowserViewManager();
  const a = Symbol();
  const events: string[] = [];
  let release!: () => void;
  const wait = new Promise<void>((resolve) => { release = resolve; });
  manager.request(a, false, async () => {
    await wait;
    events.push("created");
  });
  await Promise.resolve();
  manager.request(a, false, async () => { events.push("resize"); });
  manager.request(a, true, async () => { events.push("destroyed"); });
  await Promise.resolve();
  expect(events).toEqual([]);
  release();
  await manager.barrier(async () => {});
  expect(events).toEqual(["created", "destroyed"]);
});
