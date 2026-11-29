import { computed, onActivated, onDeactivated, ref } from "vue";
import { useViewport } from "../ui/viewport";

/**
 * 页面主操作 Teleport 到紧凑级别应用栏（#shell-appbar-actions）的开关。
 * keep-alive 缓存的后台页面也还挂着，必须只在当前激活的页面渲染，否则应用栏会叠出别的页面的按钮。
 */
export function useAppBarActions() {
  const { isCompact } = useViewport();
  const active = ref(true);
  onActivated(() => {
    active.value = true;
  });
  onDeactivated(() => {
    active.value = false;
  });
  return computed(() => isCompact.value && active.value);
}
