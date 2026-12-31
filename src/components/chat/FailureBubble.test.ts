// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { createApp, h, nextTick } from "vue";
import FailureBubble from "./FailureBubble.vue";
import UiButton from "../ui/UiButton.vue";
import UiSelect from "../ui/UiSelect.vue";
import UiTooltip from "../ui/UiTooltip.vue";
import type { ChatMessage } from "../../domain/types";
import { applyLanguageSetting } from "../../i18n";

const backend = vi.hoisted(() => ({
  getCursorHttp1ForAgent: vi.fn(async () => true),
  setCursorHttp1ForAgent: vi.fn(async (enabled: boolean) => enabled),
}));
vi.mock("../../services/backend", () => backend);

let unmount: () => void;
afterEach(() => unmount?.());

const flush = async () => {
  await new Promise((resolve) => setTimeout(resolve, 0));
  await nextTick();
};

it("selects the current Cursor HTTP version and keeps every card in sync", async () => {
  await applyLanguageSetting("zh-CN");
  const message = { content: "失败", failureReason: "cursor exited" } as ChatMessage;
  const host = document.createElement("div");
  document.body.append(host);
  const app = createApp(() => h("div", [
    h(FailureBubble, { message, cursorRuntime: true }),
    h(FailureBubble, { message, cursorRuntime: true }),
    h(FailureBubble, { message, cursorRuntime: false }),
  ]));
  app.component("UiButton", UiButton).component("UiSelect", UiSelect).component("UiTooltip", UiTooltip);
  app.mount(host);
  unmount = () => { app.unmount(); host.remove(); };
  await flush();

  expect([...host.querySelectorAll(".failure-http-label")].map((label) => label.textContent))
    .toEqual(["Cursor 网络协议", "Cursor 网络协议"]);
  const triggers = [...host.querySelectorAll<HTMLElement>("[role=combobox]")];
  expect(triggers.map((item) => item.textContent?.trim())).toEqual(["HTTP/1.1", "HTTP/1.1"]);

  triggers[0].click();
  await flush();
  const options = [...document.querySelectorAll<HTMLElement>("[role=option]")];
  expect(options.map((item) => item.textContent?.trim())).toEqual(["HTTP/2", "HTTP/1.1"]);

  options[0].click();
  await flush();
  expect(backend.setCursorHttp1ForAgent).toHaveBeenCalledWith(false);
  expect(triggers.map((item) => item.textContent?.trim())).toEqual(["HTTP/2", "HTTP/2"]);
  expect(host.textContent).toContain("已改为 HTTP/2");
});
