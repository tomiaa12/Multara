/**
 * 滚动条几何，对应 VS Code `scrollbarState.ts`（无箭头、竖向不给另一轴预留）。
 */
export const MINIMUM_SLIDER_SIZE = 20;

export interface ScrollbarGeometry {
  needed: boolean;
  sliderSize: number;
  sliderPosition: number;
  /** 滑块每移动 1px 对应 scrollTop 变化的倒数 */
  ratio: number;
}

export function scrollbarGeometry(visibleSize: number, scrollSize: number, scrollPosition: number, trackSize = visibleSize): ScrollbarGeometry {
  const visible = Math.max(0, visibleSize);
  const total = Math.max(0, scrollSize);
  const track = Math.max(0, trackSize);
  if (total <= 0 || total <= visible || track <= 0) {
    return { needed: false, sliderSize: 0, sliderPosition: 0, ratio: 0 };
  }
  const sliderSize = Math.round(Math.max(MINIMUM_SLIDER_SIZE, Math.floor((visible * track) / total)));
  const ratio = (track - sliderSize) / (total - visible);
  const sliderPosition = Math.round(Math.max(0, scrollPosition) * ratio);
  return { needed: true, sliderSize, sliderPosition, ratio };
}

/** 点轨道：让点击点落在滑块中心（VS Code 默认行为，非 scrollByPage） */
export function scrollTopForTrackClick(offset: number, geometry: ScrollbarGeometry): number {
  if (!geometry.needed || geometry.ratio === 0) return 0;
  return Math.round((offset - geometry.sliderSize / 2) / geometry.ratio);
}

/** 拖滑块：起始滑块位 + 指针位移，换回 scrollTop */
export function scrollTopForSliderDrag(startSliderPosition: number, pointerDelta: number, geometry: ScrollbarGeometry): number {
  if (!geometry.needed || geometry.ratio === 0) return 0;
  return Math.round((startSliderPosition + pointerDelta) / geometry.ratio);
}
