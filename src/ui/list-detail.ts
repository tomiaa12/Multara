/**
 * 列表 / 详情页面的布局模式（收件箱、需求运行、任务等）。
 *
 * - split：列表与详情并排。expanded / large；medium 且页面声明允许；双分段（折叠屏半折叠）。
 *   手机横屏（矮屏）退为单栏，双分段除外。
 * - detail / list：单栏。有选中项显示详情，否则显示列表。
 *
 * 级别切换只重新计算 mode，不清空选中项。单栏进入 detail 时推一条返回记录，
 * 系统返回回到列表（清空选中）；离开 detail（含切到 split）时自动消掉这条记录。
 */
import { computed, getCurrentScope, onScopeDispose, watch, type Ref } from "vue";
import { pushBackEntry } from "../components/ui/dismissable-layer";
import { SIZE_CLASS, useViewport } from "./viewport";

export const LIST_DETAIL_MODE = { split: "split", list: "list", detail: "detail" } as const;
export type ListDetailMode = (typeof LIST_DETAIL_MODE)[keyof typeof LIST_DETAIL_MODE];

export type ListDetailOptions = {
  /** medium 级别是否也并排（列表栏较窄时的页面声明），默认 false */
  allowSplitOnMedium?: boolean;
};

const SPLIT_SIZES: string[] = [SIZE_CLASS.expanded, SIZE_CLASS.large];

export function useListDetail(selectedId: Ref<string | null>, options: ListDetailOptions = {}) {
  const { size, short, isDualSegment } = useViewport();

  const wide = computed(
    () => SPLIT_SIZES.includes(size.value) || (size.value === SIZE_CLASS.medium && Boolean(options.allowSplitOnMedium)),
  );
  const mode = computed<ListDetailMode>(() => {
    if (isDualSegment.value || (wide.value && !short.value)) return LIST_DETAIL_MODE.split;
    return selectedId.value ? LIST_DETAIL_MODE.detail : LIST_DETAIL_MODE.list;
  });

  let releaseBack: (() => void) | undefined;
  function dropBackEntry() {
    releaseBack?.();
    releaseBack = undefined;
  }

  // sync：返回记录与界面状态同帧更新，避免快速点击时记录数对不上
  watch(
    mode,
    (next) => {
      if (next !== LIST_DETAIL_MODE.detail) dropBackEntry();
      else releaseBack ??= pushBackEntry(back);
    },
    { immediate: true, flush: "sync" },
  );
  if (getCurrentScope()) onScopeDispose(dropBackEntry);

  /** 回到列表；应用栏返回按钮与系统返回都走这里 */
  function back() {
    selectedId.value = null;
  }

  return { mode, back };
}
