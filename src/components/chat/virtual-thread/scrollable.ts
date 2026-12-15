/**
 * 虚拟滚动状态，对应 VS Code `vs/base/common/scrollable.ts`。
 * scrollTop 只存在于这里，不写原生 scrollTop。
 */

export const SMOOTH_SCROLL_DURATION_MS = 125;

export interface ScrollState {
  scrollTop: number;
  scrollHeight: number;
  height: number;
}

export interface ScrollEvent extends ScrollState {
  /** 由平滑动画帧触发 */
  smooth: boolean;
  scrollTopChanged: boolean;
}

type Scheduler = (callback: () => void) => number;
type Canceller = (handle: number) => void;

export function easeOutCubic(t: number): number {
  return 1 - (1 - t) ** 3;
}

export function clampScrollTop(scrollTop: number, scrollHeight: number, height: number): number {
  const max = Math.max(0, scrollHeight - height);
  return Math.min(max, Math.max(0, scrollTop));
}

/**
 * 平滑滚动的位移曲线。跨度超过 2.5 屏时拆成两段 easeOutCubic，
 * 前 33% 时间走完开头 0.75 屏，剩下时间从目标前 0.75 屏滑到目标，中间直接跳过。
 */
export function smoothPosition(from: number, to: number, viewport: number, t: number): number {
  const p = Math.min(1, Math.max(0, t));
  const distance = to - from;
  if (Math.abs(distance) <= 2.5 * viewport || viewport <= 0) {
    return from + distance * easeOutCubic(p);
  }
  const dir = Math.sign(distance);
  const stop = 0.33;
  if (p < stop) {
    return from + dir * 0.75 * viewport * easeOutCubic(p / stop);
  }
  const startTail = to - dir * 0.75 * viewport;
  return startTail + (to - startTail) * easeOutCubic((p - stop) / (1 - stop));
}

interface SmoothOperation {
  from: number;
  to: number;
  startTime: number;
  duration: number;
}

export class Scrollable {
  private state: ScrollState = { scrollTop: 0, scrollHeight: 0, height: 0 };
  private smooth: SmoothOperation | null = null;
  private frame = 0;
  private readonly listeners = new Set<(event: ScrollEvent) => void>();

  constructor(
    private duration = SMOOTH_SCROLL_DURATION_MS,
    private readonly now: () => number = () => performance.now(),
    private readonly schedule: Scheduler = (cb) => requestAnimationFrame(cb),
    private readonly cancel: Canceller = (handle) => cancelAnimationFrame(handle),
  ) {}

  get scrollTop(): number {
    return this.state.scrollTop;
  }

  get scrollHeight(): number {
    return this.state.scrollHeight;
  }

  get height(): number {
    return this.state.height;
  }

  /** 进行中动画的目标位；没有动画时就是当前位 */
  get futureScrollTop(): number {
    return this.smooth ? this.smooth.to : this.state.scrollTop;
  }

  get isSmoothScrolling(): boolean {
    return this.smooth !== null;
  }

  get maxScrollTop(): number {
    return Math.max(0, this.state.scrollHeight - this.state.height);
  }

  setSmoothDuration(duration: number): void {
    this.duration = duration;
  }

  onScroll(listener: (event: ScrollEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  setScrollDimensions(dims: { scrollHeight?: number; height?: number }): void {
    const scrollHeight = Math.max(0, dims.scrollHeight ?? this.state.scrollHeight);
    const height = Math.max(0, dims.height ?? this.state.height);
    if (scrollHeight === this.state.scrollHeight && height === this.state.height) return;
    const before = this.state.scrollTop;
    this.state = {
      scrollHeight,
      height,
      scrollTop: clampScrollTop(before, scrollHeight, height),
    };
    if (this.smooth) {
      this.smooth.to = clampScrollTop(this.smooth.to, scrollHeight, height);
    }
    this.emit(false, before);
  }

  /** 立即滚动，取消进行中的动画 */
  setScrollTopNow(scrollTop: number): void {
    this.stopSmooth();
    this.apply(scrollTop, false);
  }

  /**
   * 平滑滚动。动画中再请求时：`reuseAnimation` 保留原起点和时长只改目标，
   * 否则从当前位重新起一段动画（VS Code 的 combine）。
   */
  setScrollTopSmooth(scrollTop: number, reuseAnimation = false): void {
    const to = clampScrollTop(scrollTop, this.state.scrollHeight, this.state.height);
    if (this.duration <= 0) {
      this.setScrollTopNow(to);
      return;
    }
    if (this.smooth) {
      if (this.smooth.to === to) return;
      if (reuseAnimation) {
        this.smooth.to = to;
        return;
      }
    }
    if (!this.smooth && to === this.state.scrollTop) return;
    // 提前 10ms 起步，让第一帧就有位移
    this.smooth = {
      from: this.state.scrollTop,
      to,
      startTime: this.now() - 10,
      duration: this.duration + 10,
    };
    this.requestFrame();
  }

  dispose(): void {
    this.stopSmooth();
    this.listeners.clear();
  }

  private stopSmooth(): void {
    this.smooth = null;
    if (this.frame) {
      this.cancel(this.frame);
      this.frame = 0;
    }
  }

  private requestFrame(): void {
    if (this.frame) return;
    this.frame = this.schedule(() => {
      this.frame = 0;
      this.tick();
    });
  }

  private tick(): void {
    const op = this.smooth;
    if (!op) return;
    const t = (this.now() - op.startTime) / op.duration;
    if (t >= 1) {
      this.smooth = null;
      this.apply(op.to, true);
      return;
    }
    this.apply(smoothPosition(op.from, op.to, this.state.height, t), true);
    this.requestFrame();
  }

  private apply(scrollTop: number, smooth: boolean): void {
    const before = this.state.scrollTop;
    const next = clampScrollTop(Math.round(scrollTop), this.state.scrollHeight, this.state.height);
    if (next === before) return;
    this.state = { ...this.state, scrollTop: next };
    this.emit(smooth, before);
  }

  private emit(smooth: boolean, before: number): void {
    const event: ScrollEvent = {
      ...this.state,
      smooth,
      scrollTopChanged: before !== this.state.scrollTop,
    };
    for (const listener of [...this.listeners]) listener(event);
  }
}
