// @vitest-environment node
import { Quaternion, Vector3 } from "three";
import { describe, expect, it } from "vitest";
import { releaseDeviceRotation } from "./device-phone";

describe("设备转动松手", () => {
  it("停在转到的角度，俯仰也留着", () => {
    const yaw = new Quaternion().setFromAxisAngle(new Vector3(0, 1, 0), -0.8);
    const pitch = new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), 0.6);
    const turned = pitch.multiply(yaw);
    const settled = releaseDeviceRotation(turned);
    expect(settled.angleTo(turned)).toBeLessThan(1e-6);
  });

  it("转过半圈也不会收回来", () => {
    const turned = new Quaternion().setFromAxisAngle(new Vector3(0, 1, 0), 2);
    const settled = releaseDeviceRotation(turned);
    expect(2 * Math.atan2(settled.y, settled.w)).toBeCloseTo(2);
  });
});
