// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import { createApp, nextTick } from "vue";
import UiButton from "../components/ui/UiButton.vue";
import { locale } from "../i18n";
import RuntimeAccountMasked from "./RuntimeAccountMasked.vue";

let unmount: () => void;
const previousLocale = locale.value;

function mount(value: string) {
  const host = document.createElement("div");
  document.body.append(host);
  const app = createApp(RuntimeAccountMasked, { value });
  app.component("UiButton", UiButton);
  app.mount(host);
  unmount = () => {
    app.unmount();
    host.remove();
  };
  return host;
}

afterEach(() => {
  locale.value = previousLocale;
  unmount?.();
});

describe("RuntimeAccountMasked", () => {
  it("keeps the identifier masked until the eye button is clicked", async () => {
    locale.value = "zh-CN";
    const host = mount("user@example.com");
    const text = host.querySelector(".runtime-account-masked-text")!;
    const button = host.querySelector("button")!;

    expect(text.textContent).toBe("****@ex…om");
    expect(button.getAttribute("aria-pressed")).toBe("false");

    button.dispatchEvent(new MouseEvent("mouseenter", { bubbles: true }));
    button.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    await nextTick();
    expect(text.textContent).toBe("****@ex…om");

    button.click();
    await nextTick();
    expect(text.textContent).toBe("user@example.com");
    expect(button.getAttribute("aria-pressed")).toBe("true");
    expect(button.getAttribute("aria-label")).toBe("隐藏账号标识");

    button.click();
    await nextTick();
    expect(text.textContent).toBe("****@ex…om");
    expect(button.getAttribute("aria-pressed")).toBe("false");
    expect(button.getAttribute("aria-label")).toBe("显示完整账号标识");
  });
});
