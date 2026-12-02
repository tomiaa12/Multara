<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { Pencil, Plus } from "@lucide/vue";
import AgentAvatar from "../AgentAvatar.vue";
import AvatarPicker from "../AvatarPicker.vue";
import { t } from "../../i18n";
import { switchHost } from "../../services/remote-target";
import {
  cachedHostFace,
  loadLocalProfile,
  publishLocalProfile,
  pushLocalProfile,
  refreshHostFace,
  saveLocalProfile,
  type HostFace,
  type LocalProfile,
} from "../../services/remote-profile";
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
const faces = ref<Record<string, HostFace>>({});

function hydrateFaces() {
  const next = { ...faces.value };
  for (const host of remote.hosts) {
    const face = cachedHostFace(host.id);
    if (face) next[host.id] = face;
  }
  faces.value = next;
}

hydrateFaces();

onMounted(() => {
  void publishLocalProfile();
});

const selfName = computed(() => profile.value.name.trim());

function hostState(host: { status?: { state?: string } | null }) {
  return host.status?.state || "offline";
}

function faceOf(hostId: string) {
  return faces.value[hostId];
}

function hostNote(host: { id: string; name: string }) {
  const name = faceOf(host.id)?.name.trim() ?? "";
  return name && name !== host.name.trim() ? name : "";
}

async function refreshFaces() {
  await remote.loadHosts();
  const next = { ...faces.value };
  await Promise.all(
    remote.hosts
      .filter((host) => host.status?.state === "online")
      .map(async (host) => {
        const face = await refreshHostFace(host.id).catch(() => null);
        if (face) next[host.id] = face;
      }),
  );
  faces.value = next;
}

function open(event: MouseEvent) {
  profile.value = loadLocalProfile();
  for (const host of remote.hosts) {
    const cached = cachedHostFace(host.id);
    if (cached) faces.value = { ...faces.value, [host.id]: cached };
  }
  void refreshFaces();
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  menu.value = { x: rect.left, y: rect.top };
}

function closeMenu() {
  menu.value = null;
}

function editSelf() {
  draft.value = { ...loadLocalProfile() };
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
  <UiTooltip placement="right" :content="selfName" :disabled="!selfName">
    <button type="button" class="nav-item" :class="{ 'router-link-active': remote.isRemote }" @click="open">
      <AgentAvatar :value="profile.avatar" :name="selfName" :size="16" />
      <span class="nav-item-label">{{ selfName }}</span>
    </button>
  </UiTooltip>
  <Teleport to="body">
  <div v-if="menu" class="remote-self-menu" :style="{ left: `${menu.x}px`, top: `${menu.y}px` }" @mousedown.stop>
    <div class="remote-self-host" :class="{ 'is-current': !remote.isRemote }">
      <button type="button" class="remote-self-switch" @click="pick(null)">
        <span class="remote-conn is-online" :aria-label="connStateLabel('online')" />
        <AgentAvatar :value="profile.avatar" :name="selfName" :size="22" />
        <span class="remote-self-copy">
          <span class="remote-self-name">{{ selfName }}</span>
        </span>
      </button>
      <UiButton variant="ghost" size="icon" :tip="t('remote.profile.edit')" @click="editSelf">
        <Pencil :size="13" />
      </UiButton>
    </div>
    <button
      v-for="host in remote.hosts"
      :key="host.id"
      type="button"
      class="remote-self-host"
      :class="{ 'is-current': host.id === remote.hostId }"
      @click="pick(host.id)"
    >
      <span class="remote-conn" :class="`is-${hostState(host)}`" :aria-label="connStateLabel(host.status?.state)" />
      <AgentAvatar :value="faceOf(host.id)?.avatar" :name="host.name" :size="22" />
      <span class="remote-self-copy">
        <span class="remote-self-name">{{ host.name }}</span>
        <span v-if="hostNote(host)" class="remote-self-note">{{ hostNote(host) }}</span>
      </span>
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
.remote-self-host,
.remote-self-add,
.remote-self-switch {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 32px;
  padding: 4px 6px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: inherit;
  text-align: left;
}
.remote-self-host { padding: 0 2px 0 0; color: var(--color-text); }
button.remote-self-host { width: 100%; padding: 4px 6px; }
.remote-self-switch { flex: 1; min-width: 0; padding: 4px 6px; cursor: pointer; }
.remote-self-copy { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.remote-self-name,
.remote-self-note { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.remote-self-note { color: var(--color-text-tertiary); font-size: var(--font-size-xs); }
.remote-conn {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--color-error);
}
.remote-conn.is-online { background: var(--color-success); }
.remote-conn.is-connecting {
  background: transparent;
  border: 1.5px solid var(--color-border-strong);
  border-top-color: var(--color-text);
  animation: remote-conn-spin 0.7s linear infinite;
}
@keyframes remote-conn-spin { to { transform: rotate(360deg); } }
.remote-self-host,
.remote-self-add { cursor: pointer; }
.remote-self-host:hover,
.remote-self-add:hover { background: var(--color-surface-hover, var(--color-surface-active)); }
.remote-self-host.is-current { color: var(--color-text-strong); font-weight: var(--font-weight-semibold); }
.remote-self-add { color: var(--color-text-secondary); }
</style>
