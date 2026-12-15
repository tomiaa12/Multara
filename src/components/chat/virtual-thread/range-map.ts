/** 行高前缀和，对应 VS Code `rangeMap.ts`：位置 ↔ 下标换算，含 paddingTop。 */
export class RangeMap {
  private sizes: number[] = [];
  private prefix: number[] = [0];

  constructor(public paddingTop = 0) {}

  get count(): number {
    return this.sizes.length;
  }

  /** paddingTop + 全部行高 */
  get size(): number {
    return this.paddingTop + this.prefix[this.sizes.length]!;
  }

  sizeAt(index: number): number {
    return this.sizes[index] ?? 0;
  }

  splice(index: number, deleteCount: number, items: readonly number[] = []): void {
    this.sizes.splice(index, deleteCount, ...items);
    this.rebuildFrom(index);
  }

  set(index: number, size: number): void {
    if (index < 0 || index >= this.sizes.length || this.sizes[index] === size) return;
    this.sizes[index] = size;
    this.rebuildFrom(index);
  }

  /** 行顶位置；越界返回 -1 */
  positionAt(index: number): number {
    if (index < 0 || index >= this.sizes.length) return -1;
    return this.paddingTop + this.prefix[index]!;
  }

  /** 落在 position 上的行；paddingTop 内算第 0 行，超过末尾返回 count */
  indexAt(position: number): number {
    const count = this.sizes.length;
    if (count === 0) return 0;
    if (position < this.paddingTop) return 0;
    if (position >= this.size) return count;
    const local = position - this.paddingTop;
    let low = 0;
    let high = count - 1;
    while (low < high) {
      const mid = (low + high + 1) >> 1;
      if (this.prefix[mid]! <= local) low = mid;
      else high = mid - 1;
    }
    return low;
  }

  indexAfter(position: number): number {
    return Math.min(this.indexAt(position) + 1, this.sizes.length);
  }

  private rebuildFrom(index: number): void {
    const start = Math.max(0, Math.min(index, this.sizes.length));
    this.prefix.length = this.sizes.length + 1;
    for (let i = start; i < this.sizes.length; i += 1) {
      this.prefix[i + 1] = this.prefix[i]! + this.sizes[i]!;
    }
  }
}
