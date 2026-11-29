const RESIZE_CLASSES = ["is-resizing-panels", "is-resizing-row", "is-resizing-panes"];

export function bodyIsResizing() {
  return RESIZE_CLASSES.some((name) => document.body.classList.contains(name));
}

type LayoutEditor = {
  updateOptions(options: { automaticLayout: boolean }): void;
  layout(): void;
};

/**
 * 拖面板时关掉 automaticLayout。否则容器每变 1px 编辑器就重排一次，
 * 滚动条出现/消失还会反向改容器宽度，主线程死循环。松手后再量一次。
 */
export function pauseEditorLayoutWhileResizing(editor: LayoutEditor) {
  let paused = false;
  const sync = () => {
    const resizing = bodyIsResizing();
    if (resizing === paused) return;
    paused = resizing;
    editor.updateOptions({ automaticLayout: !resizing });
    if (!resizing) editor.layout();
  };
  const observer = new MutationObserver(sync);
  observer.observe(document.body, { attributes: true, attributeFilter: ["class"] });
  return () => observer.disconnect();
}
