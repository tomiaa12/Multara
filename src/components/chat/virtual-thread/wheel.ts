/**
 * 滚轮换算，对应 VS Code `scrollableElement._onMouseWheel` + `MouseWheelClassifier`。
 */

export const SCROLL_WHEEL_SENSITIVITY = 50;
export const FAST_SCROLL_SENSITIVITY = 5;

type WheelLike = Pick<WheelEvent, "deltaX" | "deltaY" | "deltaMode"> & {
  wheelDeltaX?: number;
  wheelDeltaY?: number;
};

/**
 * 换成「滚轮格」，正值表示向下。对齐 VS Code `StandardWheelEvent`：
 * 有 wheelDelta 时按 120 一格（WebKit / Chromium），否则行模式按 1 格、像素模式除以 40。
 */
export function normalizedWheelDelta(event: WheelLike): { x: number; y: number } {
  // deltaY 可用时一律走标准分支：合成事件里 legacy wheelDelta 与 deltaY 的符号关系不可靠
  if (event.deltaY !== 0 || event.deltaX !== 0) {
    if (event.deltaMode === 1) return { x: event.deltaX, y: event.deltaY };
    if (event.deltaMode === 2) return { x: event.deltaX * 3, y: event.deltaY * 3 };
    return { x: event.deltaX / 40, y: event.deltaY / 40 };
  }
  const legacyY = event.wheelDeltaY;
  const legacyX = event.wheelDeltaX;
  if (typeof legacyY === "number" && typeof legacyX === "number" && (legacyY !== 0 || legacyX !== 0)) {
    return { x: -legacyX / 120, y: -legacyY / 120 };
  }
  return { x: 0, y: 0 };
}

interface ClassifierItem {
  timestamp: number;
  deltaX: number;
  deltaY: number;
  score: number;
}

/** 区分物理滚轮与触控板：物理滚轮走平滑动画，触控板立即跟手。 */
export class MouseWheelClassifier {
  private readonly capacity = 5;
  private readonly memory: ClassifierItem[] = [];
  private front = -1;
  private rear = -1;

  isPhysicalMouseWheel(): boolean {
    if (this.front === -1 && this.rear === -1) return false;
    let remainingInfluence = 1;
    let score = 0;
    let iteration = 1;
    let index = this.rear;
    for (;;) {
      const influence = index === this.front ? remainingInfluence : 0.5 ** iteration;
      remainingInfluence -= influence;
      score += this.memory[index]!.score * influence;
      if (index === this.front) break;
      index = (this.capacity + index - 1) % this.capacity;
      iteration += 1;
    }
    return score <= 0.5;
  }

  accept(timestamp: number, deltaX: number, deltaY: number): void {
    const item: ClassifierItem = { timestamp, deltaX, deltaY, score: 0 };
    const previous = this.rear === -1 ? null : this.memory[this.rear]!;
    item.score = this.computeScore(item, previous);
    if (this.front === -1 && this.rear === -1) {
      this.memory[0] = item;
      this.front = 0;
      this.rear = 0;
      return;
    }
    this.rear = (this.rear + 1) % this.capacity;
    if (this.rear === this.front) this.front = (this.front + 1) % this.capacity;
    this.memory[this.rear] = item;
  }

  private computeScore(item: ClassifierItem, previous: ClassifierItem | null): number {
    if (Math.abs(item.deltaX) > 0 && Math.abs(item.deltaY) > 0) return 1;
    let score = 0.5;
    if (!isAlmostInt(item.deltaX) || !isAlmostInt(item.deltaY)) score += 0.25;
    if (previous) {
      const absDelta = Math.abs(item.deltaY) || Math.abs(item.deltaX);
      const absPrevious = Math.abs(previous.deltaY) || Math.abs(previous.deltaX);
      const max = Math.max(absDelta, absPrevious);
      const min = Math.min(absDelta, absPrevious);
      if (min > 0 && max % min === 0) score -= 0.5;
    }
    return Math.min(Math.max(score, 0), 1);
  }
}

function isAlmostInt(value: number): boolean {
  return Math.abs(Math.round(value) - value) < 0.01;
}

export interface WheelOptions {
  sensitivity?: number;
  fastSensitivity?: number;
}

/**
 * 按「未来目标位」累加滚轮位移：动画进行中连续滚动会叠加，而不是从当前帧位重算。
 * 返回 null 表示这一下没有纵向位移（交给外层处理）。
 */
export function wheelTarget(
  futureScrollTop: number,
  event: WheelLike & Pick<WheelEvent, "altKey">,
  options: WheelOptions = {},
): number | null {
  const sensitivity = options.sensitivity ?? 1;
  const delta = normalizedWheelDelta(event);
  let deltaY = delta.y * sensitivity;
  const deltaX = delta.x * sensitivity;
  // 只滚主轴
  if (Math.abs(deltaX) > Math.abs(deltaY)) deltaY = 0;
  if (deltaY === 0) return null;
  if (event.altKey) deltaY *= options.fastSensitivity ?? FAST_SCROLL_SENSITIVITY;
  const step = SCROLL_WHEEL_SENSITIVITY * deltaY;
  // 远离零取整，小位移也至少动 1px
  const rounded = step > 0 ? Math.ceil(step) : Math.floor(step);
  return futureScrollTop + rounded;
}
