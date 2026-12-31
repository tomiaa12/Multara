// @vitest-environment happy-dom
import { createApp, h, nextTick, ref } from "vue";
import { describe, expect, it, vi } from "vitest";
import { skillActionPreviews, type ActionChanges } from "../services/backend";
import SkillActions from "./SkillActions.vue";

vi.mock("../services/backend", () => ({ skillActionPreviews: vi.fn() }));
vi.mock("../i18n", () => ({ t: (key: string) => key }));

const row = {
  skill: "demo", script: "demo.js", current: false, registered: false, digest: "first",
  actions: { lookup: { required: ["id"], readOnly: true, projectContext: true } },
};
async function settle() {
  await Promise.resolve();
  await nextTick();
}
describe("SkillActions", () => {
  it("stages the reviewed digest and drops it after a manifest update", async () => {
    vi.mocked(skillActionPreviews).mockResolvedValueOnce([row]).mockResolvedValueOnce([{ ...row, digest: "next" }]);
    const changes = ref<ActionChanges>({});
    const skills = ["skill:multara:demo"];
    const app = createApp(() => h(SkillActions, {
      skillIds: skills, changes: changes.value,
      "onUpdate:changes": (v: ActionChanges) => { changes.value = v; },
    }));
    const el = document.createElement("div");
    app.mount(el);
    await settle();
    expect(el.textContent).toContain("lookup(id, project)");
    el.querySelector("article button")!.dispatchEvent(new Event("click"));
    await settle();
    expect(changes.value).toEqual({ demo: "first" });
    el.querySelector("header button")!.dispatchEvent(new Event("click"));
    await settle();
    expect(changes.value).toEqual({});
    app.unmount();
  });

  it("blocks approval with missing dependencies and allows stale grant removal", async () => {
    vi.mocked(skillActionPreviews).mockResolvedValue([{ ...row, registered: true, missing: ["dep"] }]);
    const save = vi.fn(async () => {});
    const app = createApp(SkillActions, { agentId: "a", skillIds: ["skill:multara:demo"], save });
    const el = document.createElement("div");
    app.mount(el);
    await settle();
    const buttons = el.querySelectorAll<HTMLButtonElement>("article button");
    expect(buttons[0].disabled).toBe(true);
    buttons[1].click();
    await settle();
    expect(save).toHaveBeenCalledWith({ demo: null });
    app.unmount();
  });
});
