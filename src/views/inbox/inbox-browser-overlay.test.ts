// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import { hostOverlayBlocksBrowser } from "./inbox-browser-overlay";

const frame = { left: 800, top: 80, right: 1400, bottom: 900 };

function place(el: HTMLElement, box: { left: number; top: number; width: number; height: number }) {
  el.style.position = "fixed";
  el.style.left = `${box.left}px`;
  el.style.top = `${box.top}px`;
  el.style.width = `${box.width}px`;
  el.style.height = `${box.height}px`;
}

afterEach(() => {
  document.body.innerHTML = "";
});

describe("hostOverlayBlocksBrowser", () => {
  it("hides the browser while a modal backdrop is open", () => {
    const backdrop = document.createElement("div");
    backdrop.className = "modal-backdrop";
    place(backdrop, { left: 0, top: 0, width: 1400, height: 900 });
    document.body.appendChild(backdrop);
    expect(hostOverlayBlocksBrowser(frame)).toBe(true);
  });

  it("keeps the browser when a menu stays outside the tab", () => {
    const menu = document.createElement("div");
    menu.className = "context-menu";
    menu.setAttribute("role", "menu");
    place(menu, { left: 40, top: 120, width: 180, height: 160 });
    document.body.appendChild(menu);
    expect(hostOverlayBlocksBrowser(frame)).toBe(false);
  });

  it("hides the browser when a menu overlaps the tab", () => {
    const menu = document.createElement("div");
    menu.className = "context-menu";
    menu.setAttribute("role", "menu");
    place(menu, { left: 760, top: 120, width: 180, height: 160 });
    document.body.appendChild(menu);
    expect(hostOverlayBlocksBrowser(frame)).toBe(true);
  });

  it("ignores a hidden backdrop", () => {
    const backdrop = document.createElement("div");
    backdrop.className = "modal-backdrop";
    backdrop.hidden = true;
    place(backdrop, { left: 0, top: 0, width: 1400, height: 900 });
    document.body.appendChild(backdrop);
    expect(hostOverlayBlocksBrowser(frame)).toBe(false);
  });
});
