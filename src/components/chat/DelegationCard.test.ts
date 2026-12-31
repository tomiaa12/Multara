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

function mount(item: SessionDelegation) {
  const host = document.createElement("div");
  document.body.append(host);
  const app = createApp(() => h(DelegationCard, {
    item,
  }));
  app.component("UiButton", UiButton);
  app.component("UiTooltip", (_, { slots }) => slots.default?.());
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

it("shows an avatar route and status, without a cancel action", async () => {
  await applyLanguageSetting("zh-CN");
  const host = mount(running);
  const summary = host.querySelector<HTMLButtonElement>(".delegation-summary")!;
  expect(summary.getAttribute("aria-label")).toBe("队长甲 → 队员乙 · 进行中");
  expect(summary.querySelectorAll(".agent-avatar")).toHaveLength(2);
  expect(summary.textContent).toContain("进行中");
  expect(summary.textContent).toContain("改按钮");
  expect(summary.getAttribute("aria-expanded")).toBe("false");
  expect(host.querySelector(".delegation-details")).toBeNull();

  summary.click();
  await nextTick();
  expect(summary.getAttribute("aria-expanded")).toBe("true");
  expect(host.querySelector(".delegation-brief")?.textContent).toBe("改按钮");
  expect(host.querySelector(".delegation-details button")).toBeNull();

  summary.click();
  await nextTick();
  expect(host.querySelector(".delegation-details")).toBeNull();
});

it("keeps a completed delegation collapsed until its result is requested", async () => {
  await applyLanguageSetting("zh-CN");
  const host = mount({ ...running, id: "done", status: "done", result: "按钮已改好" });
  expect(host.textContent).toContain("完成");
  expect(host.textContent).not.toContain("按钮已改好");
  host.querySelector<HTMLButtonElement>(".delegation-summary")!.click();
  await nextTick();
  expect(host.textContent).toContain("按钮已改好");
  expect(host.querySelector(".delegation-cancel")).toBeNull();
});

it("shows discussion speeches and the next speaker", async () => {
  await applyLanguageSetting("zh-CN");
  const host = mount({
    ...running,
    id: "discussion",
    kind: "discussion",
    toAgentId: null,
    status: "running",
    nextAgentId: "member",
    transcript: "队长甲：先看范围\n队员乙：范围可以",
  });
  expect(host.textContent).toContain("讨论");
  expect(host.textContent).not.toContain("队长甲：先看范围");
  host.querySelector<HTMLButtonElement>(".delegation-summary")!.click();
  await nextTick();
  expect(host.textContent).toContain("队长甲：先看范围");
  expect(host.textContent).toContain("队员乙：范围可以");
  expect(host.textContent).toContain("下一位 @队员乙");
});
