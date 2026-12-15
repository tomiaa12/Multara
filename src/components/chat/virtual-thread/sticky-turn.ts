/**
 * 粘性提问，对应 VS Code 树的 StickyScrollController（chat 只粘 1 个、限高 150px、总高不超 40% 视口）。
 * 粘住的是视口顶所在那一轮的提问副本；这一轮最后一条回复的底边上来时把它顶走。
 */
export const STICKY_MAX_HEIGHT = 150;
export const STICKY_MAX_VIEWPORT_RATIO = 0.4;

export interface StickyInput {
  scrollTop: number;
  viewportHeight: number;
  /** 视口顶所在行 */
  index: number;
  /** 该行（一轮）在内容坐标里的顶和高 */
  rowTop: number;
  rowHeight: number;
  /** 提问块在行内的上偏移与高度；行里没有提问时传 null */
  prompt: { offset: number; height: number } | null;
}

export interface StickyState {
  index: number;
  /** 粘性层的 top，≤ 0 表示正在被下一轮顶走 */
  position: number;
  height: number;
  /** 真正的提问还有一部分露在粘性层下面 */
  sourcePartiallyVisible: boolean;
}

export function stickyTurnState(input: StickyInput): StickyState | null {
  const { scrollTop, viewportHeight, index, rowTop, rowHeight, prompt } = input;
  if (!prompt || prompt.height <= 0 || viewportHeight <= 0) return null;
  const promptTop = rowTop + prompt.offset;
  // 提问顶还没滚出视口顶，不需要副本
  if (scrollTop <= promptTop) return null;
  const height = Math.min(prompt.height, STICKY_MAX_HEIGHT);
  if (height > viewportHeight * STICKY_MAX_VIEWPORT_RATIO) return null;
  const rowBottom = rowTop + rowHeight - scrollTop;
  // 本轮已经快滚完：随行底一起上移
  const position = rowBottom < height ? rowBottom - height : 0;
  if (position + height <= 0) return null;
  const promptBottom = promptTop + prompt.height - scrollTop;
  return {
    index,
    position,
    height,
    sourcePartiallyVisible: promptBottom > 0,
  };
}
