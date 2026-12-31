// @vitest-environment happy-dom
import { afterEach, expect, it } from "vitest";
import { createApp, h, nextTick } from "vue";
import ChatComposerField from "./ChatComposerField.vue";
import { collectMentions, type ComposerNode } from "./composer-content";
import { applyLanguageSetting } from "../../i18n";

let unmount: () => void;

afterEach(() => {
  unmount?.();
});

it("converts a pasted link in place and leaves an internal requirement chip intact", async () => {
  await applyLanguageSetting("zh-CN");
  const host = document.createElement("div");
  document.body.append(host);
  const requirement: ComposerNode = {
    type: "chip", id: "requirement:r1", referenceId: "r1", referenceKind: "requirement", label: "需求",
  };
  const url = "https://example.com/docs?q=1";
  const initial: ComposerNode[] = [
    requirement,
    { type: "text", value: " See " },
    { type: "chip", id: "link:l1", link: true, url },
    { type: "text", value: " for details" },
  ];
  let latest = initial;
  const app = createApp({
    render: () => h(ChatComposerField, {
      contexts: [],
      initialNodes: initial,
      onChange: (nodes: ComposerNode[]) => { latest = nodes; },
    }),
  });
  app.mount(host);
  unmount = () => { app.unmount(); host.remove(); };
  await nextTick();

  host.querySelector<HTMLElement>('[data-chip-kind="requirement"]')?.click();
  await nextTick();
  expect(document.querySelector(".composer-chip-text-action")).toBeNull();

  host.querySelector<HTMLElement>('[data-chip-kind="link"]')?.click();
  await nextTick();
  const action = document.querySelector<HTMLButtonElement>(".composer-chip-text-action");
  expect(action?.textContent).toBe("取消链接");
  action?.click();
  await nextTick();

  expect(latest.filter((node) => node.type === "chip")).toEqual([requirement]);
  expect(latest.flatMap((node) => node.type === "text" ? [node.value] : []).join(""))
    .toBe(` See ${url} for details`);

  host.querySelector(".composer-field")?.dispatchEvent(new KeyboardEvent("keydown", {
    key: "z", metaKey: true, bubbles: true, cancelable: true,
  }));
  await nextTick();
  expect(latest).toEqual(initial);
});

it("cycles agent mention intent on chip click and keeps it in the snapshot", async () => {
  await applyLanguageSetting("zh-CN");
  const host = document.createElement("div");
  document.body.append(host);
  const initial: ComposerNode[] = [{
    type: "chip",
    id: "agent:a1",
    referenceId: "a1",
    referenceKind: "agent",
    label: "甲",
  }];
  let latest: ComposerNode[] = initial;
  const app = createApp({
    render: () => h(ChatComposerField, {
      contexts: [],
      initialNodes: initial,
      onChange: (nodes: ComposerNode[]) => { latest = nodes; },
    }),
  });
  app.mount(host);
  unmount = () => { app.unmount(); host.remove(); };
  await nextTick();

  const chip = host.querySelector<HTMLElement>(".composer-chip");
  expect(chip).toBeTruthy();
  expect(chip?.dataset.mentionIntent).toBe("auto");
  expect(collectMentions(latest)).toEqual([{ kind: "agent", id: "a1", intent: "auto" }]);

  chip!.click();
  await nextTick();
  expect(chip?.dataset.mentionIntent).toBe("do");
  expect(collectMentions(latest)).toEqual([{ kind: "agent", id: "a1", intent: "do" }]);

  chip!.click();
  await nextTick();
  expect(chip?.dataset.mentionIntent).toBe("ref");
  expect(collectMentions(latest)).toEqual([{ kind: "agent", id: "a1", intent: "ref" }]);

  chip!.click();
  await nextTick();
  expect(chip?.dataset.mentionIntent).toBe("auto");
  expect(collectMentions(latest)).toEqual([{ kind: "agent", id: "a1", intent: "auto" }]);
});

it("cycles squad mention intent on chip click and keeps it in the snapshot", async () => {
  await applyLanguageSetting("zh-CN");
  const host = document.createElement("div");
  document.body.append(host);
  const initial: ComposerNode[] = [{
    type: "chip",
    id: "squad:s1",
    referenceId: "s1",
    referenceKind: "squad",
    label: "审查小队",
  }];
  let latest: ComposerNode[] = initial;
  const app = createApp({
    render: () => h(ChatComposerField, {
      contexts: [],
      initialNodes: initial,
      onChange: (nodes: ComposerNode[]) => { latest = nodes; },
    }),
  });
  app.mount(host);
  unmount = () => { app.unmount(); host.remove(); };
  await nextTick();

  const chip = host.querySelector<HTMLElement>(".composer-chip");
  expect(chip).toBeTruthy();
  expect(chip?.dataset.mentionIntent).toBe("auto");
  expect(collectMentions(latest)).toEqual([{ kind: "squad", id: "s1", intent: "auto" }]);

  chip!.click();
  await nextTick();
  expect(chip?.dataset.mentionIntent).toBe("do");
  expect(collectMentions(latest)).toEqual([{ kind: "squad", id: "s1", intent: "do" }]);

  chip!.click();
  await nextTick();
  expect(chip?.dataset.mentionIntent).toBe("ref");
  expect(collectMentions(latest)).toEqual([{ kind: "squad", id: "s1", intent: "ref" }]);
});
