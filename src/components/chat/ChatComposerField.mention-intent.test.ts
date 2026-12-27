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
