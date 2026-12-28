// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { createApp, h, nextTick } from "vue";
import DelegationCard from "./DelegationCard.vue";
import UiButton from "../ui/UiButton.vue";
import type { SessionDelegation } from "../../services/backend";
import { applyLanguageSetting } from "../../i18n";

vi.mock("../../stores/app", () => ({
  useAppStore: () => ({
    data: {
      agents: [
        { id: "lead", name: "队长甲" },
        { id: "member", name: "队员乙" },
      ],
    },
  }),
}));

let unmount: () => void;

afterEach(() => {
  unmount?.();
});

function mount(item: SessionDelegation, onCancel?: (id: string) => void) {
  const host = document.createElement("div");
  document.body.append(host);
  const app = createApp(() => h(DelegationCard, {
    item,
    onCancel,
  }));
  app.component("UiButton", UiButton);
  app.mount(host);
  unmount = () => { app.unmount(); host.remove(); };
  return host;
}

const running: SessionDelegation = {
  id: "d1",
  sessionId: "s1",
  kind: "delegate",
  fromAgentId: "lead",
  toAgentId: "member",
  brief: "改按钮",
  status: "running",
  result: null,
  afterId: null,
  createdAt: "now",
};

it("shows the route, brief, and cancel for an open delegation", async () => {
  await applyLanguageSetting("zh-CN");
  const cancelled: string[] = [];
  const host = mount(running, (id) => cancelled.push(id));
  await nextTick();
  expect(host.textContent).toContain("派单");
  expect(host.textContent).toContain("进行中");
  expect(host.textContent).toContain("队长甲 → 队员乙");
  expect(host.textContent).toContain("改按钮");
  const header = host.querySelector(".delegation-card header")!;
  expect(header.querySelector(".delegation-cancel")).not.toBeNull();
  host.querySelector<HTMLButtonElement>(".delegation-cancel")!.click();
  expect(cancelled).toEqual(["d1"]);
});

it("shows the result and hides cancel after the delegation finishes", async () => {
  await applyLanguageSetting("zh-CN");
  const host = mount({ ...running, status: "done", result: "按钮已改好" });
  await nextTick();
  expect(host.textContent).toContain("完成");
  expect(host.textContent).toContain("按钮已改好");
  expect(host.querySelector(".delegation-cancel")).toBeNull();
});

it("shows discussion speeches and the next speaker", async () => {
  await applyLanguageSetting("zh-CN");
  const host = mount({
    ...running,
    kind: "discussion",
    toAgentId: null,
    status: "running",
    nextAgentId: "member",
    transcript: "队长甲：先看范围\n队员乙：范围可以",
  });
  await nextTick();
  expect(host.textContent).toContain("讨论");
  expect(host.textContent).toContain("队长甲：先看范围");
  expect(host.textContent).toContain("队员乙：范围可以");
  expect(host.textContent).toContain("下一位 @队员乙");
});
