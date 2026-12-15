import { describe, expect, it } from "vitest";
import { RangeMap } from "./range-map";

describe("RangeMap", () => {
  it("maps positions to indexes with paddingTop", () => {
    const map = new RangeMap(10);
    map.splice(0, 0, [100, 50, 200]);
    expect(map.size).toBe(360);
    expect(map.positionAt(0)).toBe(10);
    expect(map.positionAt(2)).toBe(160);
    expect(map.positionAt(3)).toBe(-1);
    expect(map.indexAt(0)).toBe(0);
    expect(map.indexAt(109)).toBe(0);
    expect(map.indexAt(110)).toBe(1);
    expect(map.indexAt(160)).toBe(2);
    expect(map.indexAt(359)).toBe(2);
    expect(map.indexAt(360)).toBe(3);
    expect(map.indexAfter(160)).toBe(3);
  });

  it("updates prefix sums on splice and set", () => {
    const map = new RangeMap();
    map.splice(0, 0, [10, 10, 10]);
    map.splice(1, 1, [30, 40]);
    expect(map.count).toBe(4);
    expect(map.positionAt(3)).toBe(80);
    map.set(0, 20);
    expect(map.positionAt(3)).toBe(90);
    expect(map.size).toBe(100);
  });

  it("handles an empty map", () => {
    const map = new RangeMap();
    expect(map.indexAt(50)).toBe(0);
    expect(map.size).toBe(0);
  });
});
