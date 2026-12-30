import { appStorage } from "../../utils/safe-storage";
import { ref, type Ref } from "vue";

export type ScmViewMode = "list" | "tree";

export const SCM_VIEW_MODE_KEY = "multara.scm.viewMode";

function readScmViewMode(key: string): ScmViewMode {
  try {
    return appStorage.getItem(key) === "tree" ? "tree" : "list";
  } catch {
    return "list";
  }
}

const modes = new Map<string, Ref<ScmViewMode>>();

export function scmViewModeState(key = SCM_VIEW_MODE_KEY): Ref<ScmViewMode> {
  let state = modes.get(key);
  if (!state) {
    state = ref(readScmViewMode(key));
    modes.set(key, state);
  }
  return state;
}

export function setScmViewMode(next: ScmViewMode, key = SCM_VIEW_MODE_KEY) {
  scmViewModeState(key).value = next;
  try {
    appStorage.setItem(key, next);
  } catch {
    // 存储不可用时只在本次会话内生效
  }
}
