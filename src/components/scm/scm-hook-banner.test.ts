// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import { createPinia } from "pinia";
import { createApp, h, nextTick } from "vue";
import { locale } from "../../i18n";
import { previewGitRepository, previewWorkspace } from "../workbench/preview-workspace";
import ScmChangesView from "./ScmChangesView.vue";
import type { GitHookFailure } from "../workbench/git-hook-error";

const failure: GitHookFailure = {
  kind: "local_hook",
  repairable: false,
  skippable: true,
  operation: "commit",
  message: "提交被本地钩子拦住\n依赖与主检出不同，请单独安装",
};

let unmount: (() => void) | null = null;

afterEach(() => {
  unmount?.();
  unmount = null;
});

async function mountView(hookFailure: GitHookFailure | null) {
  locale.value = "zh-CN";
  const host = document.createElement("div");
  document.body.append(host);
  const app = createApp({
    render: () =>
      h(ScmChangesView, {
        workspace: previewWorkspace,
        repository: previewGitRepository,
        busy: "",
        viewMode: "list",
        compact: true,
        selected: true,
        expanded: true,
        message: "test",
        hookFailure,
      }),
  });
  app.use(createPinia());
  app.mount(host);
  unmount = () => {
    app.unmount();
    host.remove();
  };
  await nextTick();
  return host;
}

describe("ScmChangesView hook banner", () => {
  it("puts the hook notice under this repository commit button", async () => {
    const host = await mountView(failure);
    const body = host.querySelector(".scm-repository-body");
    const commit = body?.querySelector(".scm-commit-box");
    const hook = body?.querySelector(".scm-hook");
    const files = body?.querySelector(".scm-group");
    expect(commit).toBeTruthy();
    expect(hook).toBeTruthy();
    expect(files).toBeTruthy();
    expect(commit!.compareDocumentPosition(hook!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(hook!.compareDocumentPosition(files!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(hook!.textContent).toContain("提交被本地钩子拦住");
    expect(hook!.textContent).toContain("依赖与主检出不同，请单独安装");
    expect(hook!.textContent).toContain("本次跳过钩子");
  });

  it("does not render a hook notice when this repository has none", async () => {
    const host = await mountView(null);
    expect(host.querySelector(".scm-hook")).toBeNull();
    expect(host.querySelector(".scm-commit-box")).toBeTruthy();
  });
});
