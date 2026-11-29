<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { Moon, Plus, Sun, X } from "@lucide/vue";
import { applyLanguageSetting, t } from "../../i18n";
import { useAppStore } from "../../stores/app";
import SideNav, { type SideNavGroup, type SideNavItem } from "../SideNav.vue";
import RunningStatus from "../RunningStatus.vue";
import RemoteHostSwitcher from "../remote/RemoteHostSwitcher.vue";
import RemoteStatusItem from "../remote/RemoteStatusItem.vue";

const props = defineProps<{
  open: boolean;
  groups: SideNavGroup[];
  theme: "light" | "dark";
  canCreateTask: boolean;
}>();

const emit = defineEmits<{
  close: [];
  select: [item: SideNavItem];
  toggleTheme: [];
  createTask: [];
}>();

const store = useAppStore();
const panel = ref<HTMLElement | null>(null);
let returnFocus: HTMLElement | null = null;

const languageOptions = computed(() => [
  { value: "system", label: t("settings.lang.system") },
  { value: "zh-CN", label: t("settings.lang.zhCN") },
  { value: "zh-TW", label: t("settings.lang.zhTW") },
  { value: "en", label: t("settings.lang.en") },
  { value: "ja", label: t("settings.lang.ja") },
  { value: "ko", label: t("settings.lang.ko") },
]);
const language = computed(() => store.data?.settings?.language ?? "system");

async function changeLanguage(value: string) {
  void applyLanguageSetting(value);
  try {
    await store.saveSettings({ language: value });
  } catch {
    // 界面语言已生效；持久化失败时下次启动沿用旧值。
  }
}

// 焦点移入抽屉，关闭后回到触发元素
watch(
  () => props.open,
  async (open) => {
    if (!open) {
      returnFocus?.focus?.();
      returnFocus = null;
      return;
    }
    returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    await nextTick();
    panel.value?.focus();
  },
);

function select(item: SideNavItem) {
  emit("select", item);
  emit("close");
}
</script>

<template>
  <template v-if="open">
    <div class="ds-drawer-backdrop" @click="emit('close')" />
    <aside
      ref="panel"
      class="ds-drawer shell-more-drawer"
      role="dialog"
      aria-modal="true"
      :aria-label="t('shell.more')"
      tabindex="-1"
      @keydown.esc.stop="emit('close')"
    >
      <header>
        <strong>{{ t("shell.more") }}</strong>
        <UiButton size="icon" variant="ghost" :aria-label="t('common.close')" @click="emit('close')">
          <X :size="16" />
        </UiButton>
      </header>
      <div class="shell-more-body">
        <UiButton v-if="canCreateTask" variant="primary" class="shell-more-create" @click="emit('createTask'); emit('close')">
          <Plus :size="16" />
          {{ t("tasks.create") }}
        </UiButton>
        <SideNav class="shell-more-nav" :groups="groups" fixed-width :aria-label="t('shell.more')" @select="select">
          <template #footer>
            <RemoteHostSwitcher />
          </template>
        </SideNav>
      </div>
      <footer class="shell-more-foot">
        <div class="shell-more-status">
          <RunningStatus />
          <RemoteStatusItem />
        </div>
        <div class="shell-more-prefs">
          <UiSelect
            size="sm"
            :model-value="language"
            :options="languageOptions"
            :aria-label="t('settings.language')"
            @update:model-value="changeLanguage"
          />
          <UiButton
            size="icon"
            variant="ghost"
            :aria-label="theme === 'light' ? t('nav.themeDark') : t('nav.themeLight')"
            @click="emit('toggleTheme')"
          >
            <Moon v-if="theme === 'light'" :size="16" />
            <Sun v-else :size="16" />
          </UiButton>
        </div>
      </footer>
    </aside>
  </template>
</template>
