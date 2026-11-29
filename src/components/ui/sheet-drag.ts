import type { Ref } from "vue";

/** 下拉距离超过面板高度的这个比例就关闭 */
export const SHEET_DISMISS_RATIO = 0.3;
/** 或者松手前下拉速度（px/ms）够快 */
export const SHEET_DISMISS_VELOCITY = 0.6;
/** 距离太小的快速轻扫不算关闭（px） */
export const SHEET_DISMISS_MIN_DISTANCE = 24;

export function shouldDismissSheetDrag(drag: { distance: number; height: number; durationMs: number }) {
  if (drag.distance <= 0) return false;
  if (drag.height > 0 && drag.distance >= drag.height * SHEET_DISMISS_RATIO) return true;
  return drag.distance >= SHEET_DISMISS_MIN_DISTANCE && drag.distance / Math.max(drag.durationMs, 1) >= SHEET_DISMISS_VELOCITY;
}

/** 拖动手柄下拉关闭：面板跟手移动，松手后要么关闭要么回弹。把返回的处理函数绑到手柄上。 */
export function useSheetDrag(panel: Ref<HTMLElement | null>, onDismiss: () => void) {
  let drag: { startY: number; startTime: number } | null = null;
  let moved = false;

  const distanceOf = (event: PointerEvent) => Math.max(0, event.clientY - (drag?.startY ?? 0));

  function onPointerDown(event: PointerEvent) {
    if (!event.isPrimary) return;
    drag = { startY: event.clientY, startTime: event.timeStamp };
    moved = false;
    (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
    panel.value?.style.setProperty("transition", "none");
  }

  function onPointerMove(event: PointerEvent) {
    if (!drag) return;
    const distance = distanceOf(event);
    moved ||= distance > 0;
    panel.value?.style.setProperty("transform", `translateY(${distance}px)`);
  }

  function finish(event: PointerEvent, cancelled: boolean) {
    if (!drag) return;
    const dismiss = !cancelled && shouldDismissSheetDrag({
      distance: distanceOf(event),
      height: panel.value?.offsetHeight ?? 0,
      durationMs: event.timeStamp - drag.startTime,
    });
    drag = null;
    if (dismiss) {
      onDismiss();
      return;
    }
    // 回弹：恢复过渡后再清掉位移
    panel.value?.style.setProperty("transition", "transform var(--motion-duration-fast) var(--motion-ease-out)");
    panel.value?.style.removeProperty("transform");
  }

  return {
    onPointerDown,
    onPointerMove,
    onPointerUp: (event: PointerEvent) => finish(event, false),
    onPointerCancel: (event: PointerEvent) => finish(event, true),
    /** 刚拖动过（松手后会补发 click，用来忽略它） */
    wasDragged: () => moved,
  };
}
