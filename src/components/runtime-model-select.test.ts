// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { createApp, h, nextTick, ref } from "vue";
import RuntimeModelSelect from "./RuntimeModelSelect.vue";
import UiInput from "./ui/UiInput.vue";
import UiSelect from "./ui/UiSelect.vue";
import { requestRuntimeModels } from "./runtime-models-request";
import type { RuntimeModels } from "../services/backend";

vi.mock("./runtime-models-request", () => ({ requestRuntimeModels: vi.fn() }));
const query = vi.mocked(requestRuntimeModels);
const available: RuntimeModels = {
  supported: true, source: "cli", models: [{ id: "model-a", label: "Model A" }],
};
const manual: RuntimeModels = { supported: true, source: "manual", models: [] };
let unmount: () => void;

function mount() {
  const runtime = ref("codex");
  const model = ref("auto");
  const host = document.createElement("div");
  document.body.append(host);
  const app = createApp(() => h(RuntimeModelSelect, {
    compact: true, runtimeId: runtime.value, modelValue: model.value,
    "onUpdate:modelValue": (value: string) => { model.value = value; },
  }));
  app.component("UiInput", UiInput);
  app.component("UiSelect", UiSelect);
  app.component("UiButton", { render: () => null });
  app.mount(host);
  unmount = () => { app.unmount(); host.remove(); };
  return { runtime, model, host };
}

afterEach(() => {
  unmount?.();
  query.mockReset();
});

it("shows the CLI dropdown and clears it when switching to manual entry", async () => {
  query.mockResolvedValueOnce(available).mockRejectedValueOnce(new Error("offline"));
  const { host, runtime, model } = mount();
  await vi.waitFor(() => expect(host.querySelector(".ds-select")).toBeTruthy());
  runtime.value = "gemini";
  await nextTick();
  expect(host.querySelector(".ds-select")).toBeNull();
  await nextTick();
  const field = host.querySelector("input")!;
  expect(field.disabled).toBe(false);
  field.value = "custom-model";
  field.dispatchEvent(new Event("input"));
  expect(model.value).toBe("custom-model");
});

it("ignores a late model list from the previous CLI", async () => {
  let finish!: (value: RuntimeModels) => void;
  query.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
    .mockResolvedValueOnce(manual);
  const { host, runtime } = mount();
  runtime.value = "qwen";
  await nextTick();
  finish(available);
  await nextTick();
  await nextTick();
  expect(host.querySelector("input")).toBeTruthy();
  expect(host.querySelector(".ds-select")).toBeNull();
});

it("does not replace the focused input while the user is typing", async () => {
  query.mockResolvedValueOnce(available);
  const { host } = mount();
  const field = host.querySelector("input")!;
  field.focus();
  await nextTick();
  await nextTick();
  expect(host.querySelector("input")).toBe(field);
  field.blur();
  await nextTick();
  expect(host.querySelector(".ds-select")).toBeTruthy();
});
