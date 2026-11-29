// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import {
  SHEET_DISMISS_MIN_DISTANCE,
  SHEET_DISMISS_RATIO,
  shouldDismissSheetDrag,
  useSheetDrag,
} from "./sheet-drag";

describe("shouldDismissSheetDrag", () => {
  const HEIGHT = 400;

  it("下拉超过面板高度的比例就关闭", () => {
    expect(shouldDismissSheetDrag({ distance: HEIGHT * SHEET_DISMISS_RATIO, height: HEIGHT, durationMs: 1000 })).toBe(true);
    expect(shouldDismissSheetDrag({ distance: HEIGHT * SHEET_DISMISS_RATIO - 1, height: HEIGHT, durationMs: 1000 })).toBe(false);
  });

  it("距离不够但很快的轻扫也关闭；太短的轻扫不算", () => {
    expect(shouldDismissSheetDrag({ distance: 60, height: HEIGHT, durationMs: 50 })).toBe(true);
    expect(shouldDismissSheetDrag({ distance: SHEET_DISMISS_MIN_DISTANCE - 1, height: HEIGHT, durationMs: 1 })).toBe(false);
  });

  it("向上拖不关闭", () => {
    expect(shouldDismissSheetDrag({ distance: 0, height: HEIGHT, durationMs: 10 })).toBe(false);
  });
});

describe("useSheetDrag", () => {
  function setup() {
    const panel = document.createElement("div");
    Object.defineProperty(panel, "offsetHeight", { value: 400 });
    const onDismiss = vi.fn();
    const drag = useSheetDrag(ref(panel), onDismiss);
    const event = (type: string, clientY: number, timeStamp: number) => {
      const pointerEvent = new PointerEvent(type, { clientY, pointerId: 1, isPrimary: true });
      Object.defineProperty(pointerEvent, "timeStamp", { value: timeStamp });
      return pointerEvent;
    };
    return { panel, onDismiss, drag, event };
  }

  it("面板跟手下移；拖得够远松手关闭", () => {
    const { panel, onDismiss, drag, event } = setup();
    drag.onPointerDown(event("pointerdown", 100, 0));
    drag.onPointerMove(event("pointermove", 160, 100));
    expect(panel.style.transform).toBe("translateY(60px)");
    drag.onPointerUp(event("pointerup", 260, 800));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("拖得不够松手回弹：清掉位移且不关闭", () => {
    const { panel, onDismiss, drag, event } = setup();
    drag.onPointerDown(event("pointerdown", 100, 0));
    drag.onPointerMove(event("pointermove", 130, 500));
    drag.onPointerUp(event("pointerup", 130, 1000));
    expect(onDismiss).not.toHaveBeenCalled();
    expect(panel.style.transform).toBe("");
    expect(drag.wasDragged()).toBe(true);
  });

  it("系统取消手势不关闭，向上拖不位移", () => {
    const { panel, onDismiss, drag, event } = setup();
    drag.onPointerDown(event("pointerdown", 100, 0));
    drag.onPointerMove(event("pointermove", 40, 50));
    expect(panel.style.transform).toBe("translateY(0px)");
    drag.onPointerCancel(event("pointercancel", 300, 60));
    expect(onDismiss).not.toHaveBeenCalled();
  });
});
