// @vitest-environment node
import { CanvasTexture } from "three";
import { describe, expect, it } from "vitest";
import { ANDROID_FOLD, createAndroidFoldScene, foldHingeAngle, isFoldInnerAspect } from "./device-fold";

describe("Android 折叠机框", () => {
  it("内屏默认宽高比是 2076/2152，合页角缺省时合上为 0、其余为 180", () => {
    expect(ANDROID_FOLD.innerAspect).toBeCloseTo(2076 / 2152);
    expect(isFoldInnerAspect(ANDROID_FOLD.innerAspect)).toBe(true);
    expect(isFoldInnerAspect(9 / 20)).toBe(false);
    expect(foldHingeAngle({ hingeAngle: null, posture: "closed" })).toBe(0);
    expect(foldHingeAngle({ hingeAngle: null, posture: "opened" })).toBe(180);
    expect(foldHingeAngle({ hingeAngle: 95, posture: "half_opened" })).toBe(95);
  });

  it("合上时左屏转到背面，展开时两半摊平", () => {
    const canvas = { width: 2, height: 2 } as HTMLCanvasElement;
    const scene = createAndroidFoldScene(new CanvasTexture(canvas), { rotation: 0 }, 180);
    const left = scene.orientation.children[0];
    expect(left?.rotation.y).toBeCloseTo(0);
    scene.setAngle(0);
    expect(left?.rotation.y).toBeCloseTo(Math.PI);
    scene.dispose();
  });
});
