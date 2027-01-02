// @vitest-environment happy-dom
import { createApp, nextTick } from "vue";
import { expect, it, vi } from "vitest";
import ProjectMemoryPanel from "./ProjectMemoryPanel.vue";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("../../services/dev-backend", () => ({ invoke }));
vi.mock("../../services/remote-target", () => ({ remoteHostId: () => null }));
vi.mock("../../i18n", () => ({ t: (key: string) => key }));
vi.mock("../ui/confirm-dialog", () => ({ confirmDialog: async () => true }));
vi.mock("../ui/UiButton.vue", () => ({ default: { template: "<button><slot /></button>" } }));
vi.mock("./EditorWithDiff.vue", () => ({ default: {
  props: ["content"],
  template: '<textarea :value="content" @input="$emit(\'change\', $event.target.value, true)" />',
} }));
vi.mock("./WorkspaceFileTree.vue", () => ({ default: { template: "<div />" } }));
vi.mock("./MarkdownPreview.vue", () => ({ default: { template: "<div />" } }));
vi.mock("./MarkdownSourceSwitch.vue", () => ({ default: { template: "<div />" } }));

it("restores drafts across layouts, isolates requirements and preserves edits on conflict", async () => {
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "list_project_memory") return [{ name: "MEMORY.md", content: "old", revision: "v1" }];
    throw "memory_conflict";
  });
  const host = document.body.appendChild(document.createElement("div"));
  const target = document.body.appendChild(document.createElement("div"));
  async function mount(projectId: string, split = false) {
    const app = createApp(ProjectMemoryPanel, { projectId, target: split ? null : target });
    app.mount(host);
    await nextTick();
    await nextTick();
    const area = (split ? host : target).querySelector("textarea")!;
    return { app, area };
  }
  const first = await mount("a", true);
  first.area.value = "draft";
  first.area.dispatchEvent(new Event("input"));
  first.app.unmount();
  const other = await mount("b");
  expect(other.area.value).toBe("old");
  other.app.unmount();
  const restored = await mount("a");
  expect(restored.area.value).toBe("draft");
  restored.area.dispatchEvent(new KeyboardEvent("keydown", { key: "s", ctrlKey: true, bubbles: true }));
  await nextTick();
  await nextTick();
  expect(invoke).toHaveBeenCalledWith("save_project_memory", {
    projectId: "a", name: "MEMORY.md", content: "draft", revision: "v1",
  });
  expect(host.textContent).toContain("projectMemory.conflict");
  expect(restored.area.value).toBe("draft");
  restored.app.unmount();
  host.remove();
  target.remove();
});
