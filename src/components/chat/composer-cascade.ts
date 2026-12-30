export type CascadePane = "categories" | "results";

export type CascadeNavigationState = {
  pane: CascadePane;
  categoryIndex: number;
  resultIndex: number;
};

export type CascadeNavigationIntent = "none" | "close" | "enter-results" | "activate-result";

export function navigateCascade(
  state: CascadeNavigationState,
  key: string,
  categoryCount: number,
  resultCount: number,
): { state: CascadeNavigationState; intent: CascadeNavigationIntent; handled: boolean } {
  if (key === "Escape") return { state, intent: "close", handled: true };
  if ((key === "ArrowLeft" && state.pane === "categories") || (key === "ArrowRight" && state.pane === "results")) {
    return { state, intent: "close", handled: false };
  }
  if (key === "ArrowLeft") {
    return {
      state: { ...state, pane: "categories" },
      intent: "none",
      handled: true,
    };
  }
  if (key === "ArrowRight") {
    return {
      state: { ...state, pane: "results", resultIndex: 0 },
      intent: "enter-results",
      handled: true,
    };
  }
  if (key === "ArrowDown" || key === "ArrowUp") {
    const count = state.pane === "categories" ? categoryCount : resultCount;
    if (!count) return { state, intent: "none", handled: true };
    const direction = key === "ArrowDown" ? 1 : -1;
    const current = state.pane === "categories" ? state.categoryIndex : state.resultIndex;
    const next = (current + direction + count) % count;
    return {
      state: state.pane === "categories"
        ? { ...state, categoryIndex: next, resultIndex: 0 }
        : { ...state, resultIndex: next },
      intent: "none",
      handled: true,
    };
  }
  if (key === "Enter" || key === "Tab") {
    if (state.pane === "categories") {
      return {
        state: { ...state, pane: "results", resultIndex: 0 },
        intent: "enter-results",
        handled: true,
      };
    }
    // 结果为空时 Enter 不拦截，让输入框正常发送；并关掉浮层
    if (key === "Enter" && resultCount === 0) {
      return { state, intent: "close", handled: false };
    }
    return { state, intent: "activate-result", handled: true };
  }
  return { state, intent: "none", handled: false };
}

export function matchesCascadeQuery(label: string, description: string | undefined, query: string) {
  const normalized = query.trim().toLocaleLowerCase();
  if (!normalized) return true;
  return `${label} ${description ?? ""}`.toLocaleLowerCase().includes(normalized);
}

export function nextCascadeVisibleCount(current: number | undefined, total: number, pageSize: number) {
  return Math.min((current ?? pageSize) + pageSize, total);
}

/** 正文 @ 的人一次列全。文件、任务、群仍按页展开。 */
export function cascadeShowsAll(categoryId: string | undefined, groupId: string): boolean {
  if (categoryId === "agent" && (groupId === "agents" || groupId === "squads")) return true;
  if (categoryId === "integration" && !groupId.endsWith(":groups")) return true;
  return false;
}

/** 目标超出可视区时，返回能把它露出来的 scrollTop。已经完全在里面则不变。 */
export function scrollTopToReveal(
  scrollTop: number,
  viewTop: number,
  viewBottom: number,
  itemTop: number,
  itemBottom: number,
  pad = 4,
): number {
  if (itemTop < viewTop + pad) return scrollTop - (viewTop + pad - itemTop);
  if (itemBottom > viewBottom - pad) return scrollTop + (itemBottom - (viewBottom - pad));
  return scrollTop;
}
