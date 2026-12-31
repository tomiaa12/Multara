// 虚拟消息列表只在内层滚动区到达边界后接管滚轮。
const NESTED_SCROLL_SELECTOR =
  ".user-prompt.is-expanded .composer-field, .shell-body > .clip-scroll-view";
const EDGE_TOLERANCE_PX = 1;

export function nestedScrollHasRoom(target: EventTarget | null, deltaY: number): boolean {
  if (!(target instanceof Element) || !deltaY) return false;
  const scroll = target.closest<HTMLElement>(NESTED_SCROLL_SELECTOR);
  if (!scroll) return false;
  const end = scroll.scrollHeight - scroll.clientHeight;
  if (end <= EDGE_TOLERANCE_PX) return false;
  return deltaY < 0
    ? scroll.scrollTop > EDGE_TOLERANCE_PX
    : scroll.scrollTop < end - EDGE_TOLERANCE_PX;
}
