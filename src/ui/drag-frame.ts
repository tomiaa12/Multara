/** 把拖拽中的连续 pointermove 收成每帧至多一次，避免每个事件都触发布局。 */
export function createDragFrame() {
  let frame = 0;
  let pending: (() => void) | null = null;
  return {
    schedule(task: () => void) {
      pending = task;
      if (frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        const task = pending;
        pending = null;
        task?.();
      });
    },
    flush() {
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
      const task = pending;
      pending = null;
      task?.();
    },
  };
}
