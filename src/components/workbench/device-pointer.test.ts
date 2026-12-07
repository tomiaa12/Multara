// @vitest-environment node
import { describe, expect, it } from "vitest";
import { mapPointerToDevice } from "./device-pointer";

describe("设备画面坐标", () => {
  it("点在留白上不算", () => {
    expect(mapPointerToDevice({
      clientX: 1,
      clientY: 200,
      left: 0,
      top: 0,
      boxWidth: 400,
      boxHeight: 400,
      width: 100,
      height: 200,
    })).toBeNull();
  });

  it("按 contain 的缩放换算到设备像素", () => {
    expect(mapPointerToDevice({
      clientX: 200,
      clientY: 100,
      left: 0,
      top: 0,
      boxWidth: 400,
      boxHeight: 400,
      width: 100,
      height: 200,
    })).toEqual({ x: 50, y: 50 });
  });
});
