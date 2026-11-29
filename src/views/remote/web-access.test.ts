import { describe, expect, it } from "vitest";
import { displayUrl, networkKind } from "./web-access";

describe("networkKind", () => {
  it.each([
    ["100.101.2.3", "Tailscale", "virtual"],
    ["100.64.0.1", "Ethernet", "virtual"],
    ["100.127.255.254", "Ethernet", "virtual"],
    ["fd7a:115c:a1e0::1", "eth0", "virtual"],
    ["10.147.20.5", "ZeroTier One [8056c2e21c000001]", "virtual"],
    ["10.147.20.5", "ztabcdef", "virtual"],
    ["10.0.0.2", "utun4", "virtual"],
    ["192.168.1.20", "Wi-Fi", "lan"],
    ["10.0.0.8", "en0", "lan"],
    ["100.63.0.1", "Ethernet", "lan"],
    ["100.128.0.1", "Ethernet", "lan"],
  ])("%s on %s → %s", (address, iface, expected) => {
    expect(networkKind({ address, interface: iface })).toBe(expected);
  });
});

describe("displayUrl", () => {
  it("去掉配对码参数", () => {
    expect(displayUrl("http://192.168.1.20:43131/?pair=ABCD2345")).toBe("http://192.168.1.20:43131/");
    expect(displayUrl("http://192.168.1.20:43131/")).toBe("http://192.168.1.20:43131/");
  });
});
