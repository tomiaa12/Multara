import type { RemoteWebAddress } from "../../domain/remote";

/** 虚拟网络：流量已由隧道加密，HTTP 可放心用；其余按局域网处理。 */
export type NetworkKind = "virtual" | "lan";

const VIRTUAL_INTERFACE = /tailscale|zerotier|^zt|wireguard|^wg\d|^utun/i;
/** Tailscale 的 IPv4 来自 CGNAT 段 100.64.0.0/10，IPv6 在 fd7a:115c:a1e0::/48 */
const TAILSCALE_FIRST_OCTET = 100;
const CGNAT_SECOND_OCTET_MIN = 64;
const CGNAT_SECOND_OCTET_MAX = 127;
const TAILSCALE_IPV6_PREFIX = "fd7a:115c:a1e0";

function isTailscaleAddress(address: string) {
  const [first, second] = address.split(".").map(Number);
  const cgnat = first === TAILSCALE_FIRST_OCTET && second >= CGNAT_SECOND_OCTET_MIN && second <= CGNAT_SECOND_OCTET_MAX;
  return cgnat || address.toLowerCase().startsWith(TAILSCALE_IPV6_PREFIX);
}

export function networkKind(address: Pick<RemoteWebAddress, "address" | "interface">): NetworkKind {
  return VIRTUAL_INTERFACE.test(address.interface) || isTailscaleAddress(address.address) ? "virtual" : "lan";
}

/** 展示用地址：去掉末尾的 `?pair=<code>`，复制与二维码仍用完整 url。 */
export function displayUrl(url: string) {
  return url.split("?")[0];
}
