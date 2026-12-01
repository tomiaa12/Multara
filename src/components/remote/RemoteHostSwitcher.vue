<script setup lang="ts">
import { computed, ref } from "vue";
import { Monitor, Pencil, Plus, Server } from "@lucide/vue";
import AgentAvatar from "../AgentAvatar.vue";
import AvatarPicker from "../AvatarPicker.vue";
import { t } from "../../i18n";
import { switchHost } from "../../services/remote-target";
import { loadLocalProfile, pushLocalProfile, saveLocalProfile, type LocalProfile } from "../../services/remote-profile";
import { useRemoteStore } from "../../stores/remote";
import RemoteAddHostDialog from "../../views/remote/RemoteAddHostDialog.vue";
import { connStateLabel } from "./remote-labels";

defineProps<{ collapsed?: boolean }>();

const remote = useRemoteStore();
const menu = ref<{ x: number; y: number } | null>(null);
const editing = ref(false);
const adding = ref(false);
const draft = ref<LocalProfile>({ name: "", avatar: "" });
const profile = ref<LocalProfile>(loadLocalProfile());

const selfName = computed(() => profile.value.name || t("remote.host.local"));

function open(event: MouseEvent) {
  profile.value = loadLocalProfile();
  void remote.loadHosts();
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  menu.value = { x: rect.left, y: rect.top };
}

function closeMenu() {
  menu.value = null;
}

function editSelf() {
  draft.value = { ...loadLocalProfile() };
  if (!draft.value.name) draft.value.name = t("remote.host.local");
  editing.value = true;
}

async function saveSelf() {
  const name = draft.value.name.trim();
  if (!name) return;
  const next = { name, avatar: draft.value.avatar };
  saveLocalProfile(next);
  profile.value = next;
  editing.value = false;
  await Promise.all(
    remote.hosts
      .filter((host) => host.status?.state === "online")
      .map((host) => pushLocalProfile(host.id).catch(() => undefined)),
  );
}

function pick(id: string | null) {
  closeMenu();
  switchHost(id);
}
</script>

<template>
  <UiTooltip placement="right" :content="t('remote.host.local')">
    <button type="button" class="nav-item" :class="{ 'router-link-active': remote.isRemote }" @click="open">
      <Monitor :size="16" />
      <span class="nav-item-label">{{ t("remote.host.local") }}</span>
    </button>
  </UiTooltip>
  <Teleport to="body">
  <div v-if="menu" class="remote-self-menu" :style="{ left: `${menu.x}px`, top: `${menu.y}px` }" @mousedown.stop>
    <div class="remote-self-row">
      <AgentAvatar v-if="profile.avatar" :value="profile.avatar" :name="selfName" :size="22" />
      <Monitor v-else :size="16" />
      <span class="remote-self-name">{{ selfName }}</span>
      <UiButton variant="ghost" size="icon" :tip="t('remote.profile.edit')" @click="editSelf">
        <Pencil :size="13" />
      </UiButton>
    </div>
    <button type="button" class="remote-self-host" :class="{ 'is-current': !remote.isRemote }" @click="pick(null)">
      {{ t("remote.host.local") }}
    </button>
    <button
      v-for="host in remote.hosts"
      :key="host.id"
      type="button"
      class="remote-self-host"
      :class="{ 'is-current': host.id === remote.hostId }"
      @click="pick(host.id)"
    >
      <Server :size="14" />
      <span>{{ t("remote.host.option", { name: host.name, state: connStateLabel(host.status?.state) }) }}</span>
    </button>
    <button type="button" class="remote-self-add" @click="adding = true; menu = null">
      <Plus :size="14" /> {{ t("remote.hosts.add") }}
    </button>
  </div>
  <div v-if="menu" class="remote-self-backdrop" @mousedown="closeMenu" />
  </Teleport>
  <UiModal v-if="editing" @close="editing = false">
    <form class="modal domain-modal" @submit.prevent="saveSelf">
      <header class="modal-heading">
        <h2>{{ t("remote.profile.title") }}</h2>
      </header>
      <div class="modal-body">
        <AvatarPicker v-model="draft.avatar" :name="draft.name" />
        <label>{{ t("remote.profile.name") }}<UiInput v-model="draft.name" maxlength="64" /></label>
      </div>
      <footer class="modal-actions">
        <UiButton type="button" @click="editing = false">{{ t("common.cancel") }}</UiButton>
        <UiButton type="submit" variant="primary" :disabled="!draft.name.trim()">{{ t("common.save") }}</UiButton>
      </footer>
    </form>
  </UiModal>
  <RemoteAddHostDialog v-if="adding" @close="adding = false" @paired="adding = false; remote.loadHosts()" />
</template>

<style scoped>
.remote-self-backdrop {
  position: fixed;
  inset: 0;
  z-index: 40;
}
.remote-self-menu {
  position: fixed;
  z-index: 41;
  transform: translateY(calc(-100% - 6px));
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 220px;
  max-width: 280px;
  padding: 6px;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md);
  background: var(--color-surface-raised);
  box-shadow: var(--shadow-lg);
}
.remote-self-row,
.remote-self-host,
.remote-self-add {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 32px;
  padding: 4px 6px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--color-text);
  text-align: left;
}
.remote-self-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.remote-self-host,
.remote-self-add { cursor: pointer; }
.remote-self-host:hover,
.remote-self-add:hover { background: var(--color-surface-hover, var(--color-surface-active)); }
.remote-self-host.is-current { color: var(--color-text-strong); font-weight: var(--font-weight-semibold); }
.remote-self-add { color: var(--color-text-secondary); }
</style>
