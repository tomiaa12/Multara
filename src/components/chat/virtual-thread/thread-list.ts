/**
 * 虚拟列表布局核心，对应 VS Code `listView.ts` 的动态行高部分。
 * 只管数字：条目、行高、可视范围、scrollTop。DOM 和 Vue 由 ChatThreadList 负责。
 */
import { RangeMap } from "./range-map";
import { Scrollable } from "./scrollable";

export const DEFAULT_ROW_HEIGHT = 200;
/** 距底这点以内算在底部（VS Code chat 用 2px） */
export const AT_BOTTOM_TOLERANCE_PX = 2;
const HEIGHT_CACHE_LIMIT = 4000;

/** 行卸载后仍记住实测高度，下次进入范围直接用；按宽度区分。 */
const heightCache = new Map<string, { height: number; width: number }>();

export function cachedRowHeight(id: string, width: number): number | undefined {
  const hit = heightCache.get(id);
  return hit && hit.width === width ? hit.height : undefined;
}

function rememberRowHeight(id: string, height: number, width: number): void {
  heightCache.delete(id);
  heightCache.set(id, { height, width });
  if (heightCache.size > HEIGHT_CACHE_LIMIT) {
    const oldest = heightCache.keys().next().value;
    if (oldest !== undefined) heightCache.delete(oldest);
  }
}

export function clearRowHeightCache(): void {
  heightCache.clear();
}

interface Item {
  id: string;
  size: number;
  /** 上次实测时的宽度；与当前宽度不同即视为未测 */
  measuredWidth: number;
}

export interface RenderRange {
  start: number;
  end: number;
}

export interface ThreadListOptions {
  defaultRowHeight?: number;
  paddingTop?: number;
  paddingBottom?: number;
  smoothDuration?: number;
  scrollable?: Scrollable;
}

export class ThreadListLayout {
  readonly scrollable: Scrollable;
  private readonly rangeMap: RangeMap;
  private items: Item[] = [];
  private indexById = new Map<string, number>();
  private width = 0;
  private readonly defaultRowHeight: number;
  private paddingBottom: number;
  /** 贴底锚定：内容变化后 scrollTop 直接压到底（VS Code scrollAnchorAtBottom） */
  anchorAtBottom = true;

  constructor(options: ThreadListOptions = {}) {
    this.defaultRowHeight = options.defaultRowHeight ?? DEFAULT_ROW_HEIGHT;
    this.paddingBottom = options.paddingBottom ?? 0;
    this.rangeMap = new RangeMap(options.paddingTop ?? 0);
    this.scrollable = options.scrollable ?? new Scrollable(options.smoothDuration);
  }

  get count(): number {
    return this.items.length;
  }

  get contentHeight(): number {
    return this.rangeMap.size;
  }

  get scrollHeight(): number {
    return this.rangeMap.size + this.paddingBottom;
  }

  get scrollTop(): number {
    return this.scrollable.scrollTop;
  }

  get viewportHeight(): number {
    return this.scrollable.height;
  }

  get renderWidth(): number {
    return this.width;
  }

  idAt(index: number): string | undefined {
    return this.items[index]?.id;
  }

  indexOf(id: string): number {
    return this.indexById.get(id) ?? -1;
  }

  elementTop(index: number): number {
    return this.rangeMap.positionAt(index);
  }

  elementHeight(index: number): number {
    return this.rangeMap.sizeAt(index);
  }

  needsMeasure(index: number): boolean {
    const item = this.items[index];
    return !item || item.measuredWidth !== this.width;
  }

  isAtBottom(): boolean {
    return this.scrollTop + this.viewportHeight >= this.scrollHeight - AT_BOTTOM_TOLERANCE_PX;
  }

  setPadding(paddingTop: number, paddingBottom: number): void {
    if (paddingTop === this.rangeMap.paddingTop && paddingBottom === this.paddingBottom) return;
    this.rangeMap.paddingTop = paddingTop;
    this.paddingBottom = paddingBottom;
    this.syncDimensions();
  }

  /**
   * 同步条目列表（按 id diff）。已有条目保留高度；新条目用缓存或默认估值。
   * 有行插在视口上方时，锚住视口里第一整行，不让可见内容跳动。
   */
  setItems(ids: readonly string[]): void {
    const anchor = this.anchorAtBottom ? null : this.captureAnchor();
    const previous = new Map(this.items.map((item) => [item.id, item]));
    this.items = ids.map((id) => previous.get(id) ?? this.newItem(id));
    this.indexById = new Map(this.items.map((item, index) => [item.id, index]));
    this.rangeMap.splice(0, this.rangeMap.count, this.items.map((item) => item.size));
    this.syncDimensions();
    this.restore(anchor);
  }

  /** 视口尺寸变化。宽度变了所有实测作废（lastDynamicHeightWidth 语义），估值改用缓存。 */
  layout(height: number, width: number): void {
    if (width !== this.width) {
      const anchor = this.anchorAtBottom ? null : this.captureAnchor();
      this.width = width;
      this.items.forEach((item, index) => {
        const cached = cachedRowHeight(item.id, width);
        if (cached !== undefined) {
          item.size = cached;
          item.measuredWidth = width;
          this.rangeMap.set(index, cached);
        }
      });
      this.scrollable.setScrollDimensions({ height, scrollHeight: this.scrollHeight });
      this.restore(anchor);
      return;
    }
    this.scrollable.setScrollDimensions({ height, scrollHeight: this.scrollHeight });
    if (this.anchorAtBottom) this.scrollable.setScrollTopNow(this.scrollable.maxScrollTop);
  }

  /** 可见即渲染，不加 overscan（VS Code getRenderRange） */
  renderRange(scrollTop = this.scrollTop, height = this.viewportHeight): RenderRange {
    if (this.items.length === 0 || height <= 0) return { start: 0, end: 0 };
    const start = this.rangeMap.indexAt(scrollTop);
    const end = Math.max(start, this.rangeMap.indexAfter(scrollTop + height - 1));
    return { start: Math.min(start, this.items.length), end: Math.min(end, this.items.length) };
  }

  /**
   * 写入一行的实测高度。行在视口上方：scrollTop 平移差值，可见内容不动；
   * 行在视口内或下方：下方内容随之移动；贴底时直接压到底。
   * 返回高度是否真的变了。
   */
  updateElementHeight(id: string, height: number): boolean {
    const index = this.indexOf(id);
    if (index < 0 || height <= 0) return false;
    const item = this.items[index]!;
    rememberRowHeight(id, height, this.width);
    item.measuredWidth = this.width;
    if (item.size === height) return false;
    const anchor = this.anchorAtBottom ? null : this.captureAnchor();
    item.size = height;
    this.rangeMap.set(index, height);
    this.syncDimensions();
    // 锚行在改动行下方（改动行在视口上方或是半露的首行）时，保持锚行屏幕位置；否则下方内容顺移
    if (this.anchorAtBottom || (anchor && anchor.index > index)) this.restore(anchor);
    return true;
  }

  /** 把某行滚到视口内。relativeTop=0 顶对齐，1 底对齐（VS Code List.reveal） */
  reveal(index: number, relativeTop = 0, offset = 0): number {
    if (index < 0 || index >= this.items.length) return this.scrollTop;
    const top = this.elementTop(index);
    const size = this.elementHeight(index);
    const clamped = Math.min(1, Math.max(0, relativeTop));
    return top + (size - this.viewportHeight) * clamped + offset;
  }

  /** 滚到末行底（revealLastItem） */
  scrollToEnd(): void {
    this.scrollable.setScrollTopNow(this.scrollable.maxScrollTop);
  }

  setScrollTop(scrollTop: number, smooth = false): void {
    if (smooth) this.scrollable.setScrollTopSmooth(scrollTop);
    else this.scrollable.setScrollTopNow(scrollTop);
  }

  /** 视口内第一整行与它到视口顶的距离，用来在高度修正后保持它不动（VS Code anchor） */
  captureAnchor(): { index: number; id: string; delta: number } | null {
    if (this.items.length === 0) return null;
    const scrollTop = this.scrollTop;
    let index = this.rangeMap.indexAt(scrollTop);
    if (index >= this.items.length) return null;
    if (this.elementTop(index) !== scrollTop && index + 1 < this.items.length) index += 1;
    return { index, id: this.items[index]!.id, delta: this.elementTop(index) - scrollTop };
  }

  private restore(anchor: { id: string; delta: number } | null): void {
    if (this.anchorAtBottom) {
      this.scrollable.setScrollTopNow(this.scrollable.maxScrollTop);
      return;
    }
    if (!anchor) return;
    const index = this.indexOf(anchor.id);
    if (index < 0) return;
    this.scrollable.setScrollTopNow(this.elementTop(index) - anchor.delta);
  }

  private newItem(id: string): Item {
    const cached = cachedRowHeight(id, this.width);
    return cached !== undefined
      ? { id, size: cached, measuredWidth: this.width }
      : { id, size: this.defaultRowHeight, measuredWidth: -1 };
  }

  private syncDimensions(): void {
    this.scrollable.setScrollDimensions({ scrollHeight: this.scrollHeight });
  }
}
