<script setup lang="ts">
import { reactive, ref } from "vue";
import { X } from "@lucide/vue";
import { t } from "../../i18n";
import UiModal from "../ui/UiModal.vue";

export interface StatusEditorItem {
  id: string;
  name: string;
  locked: boolean;
  fixed: boolean;
}

const props = defineProps<{
  items: StatusEditorItem[];
}>();

const emit = defineEmits<{
  close: [];
  reorder: [ids: string[]];
  rename: [id: string, name: string];
  remove: [id: string];
  create: [name: string];
}>();

const name = reactive({ value: "" });
const drafts = reactive<Record<string, string>>({});
const listEl = ref<{ $el?: HTMLElement } | HTMLElement | null>(null);
const draggingId = ref("");

function listNode(): HTMLElement | null {
  const value = listEl.value;
  if (!value) return null;
  if (value instanceof HTMLElement) return value;
  return value.$el instanceof HTMLElement ? value.$el : null;
}

function submitCreate() {
  const next = name.value.trim();
  if (!next) return;
  emit("create", next);
  name.value = "";
}

function commit(id: string, fallback: string) {
  if (props.items.some((item) => item.id === id && item.locked)) return;
  emit("rename", id, drafts[id] ?? fallback);
}

function onDraft(id: string, value: unknown) {
  if (props.items.some((item) => item.id === id && item.locked)) return;
  drafts[id] = String(value ?? "");
}

/** 布局位置，去掉 FLIP 的 transform，避免补位动画把落点算偏。 */
function layoutTop(el: HTMLElement): number {
  const rect = el.getBoundingClientRect();
  const transform = getComputedStyle(el).transform;
  if (!transform || transform === "none") return rect.top;
  return rect.top - new DOMMatrix(transform).m42;
}

function startDrag(id: string, event: PointerEvent) {
  if (event.button !== 0 || !listNode()) return;
  event.preventDefault();
  draggingId.value = id;

  const move = (ev: PointerEvent) => {
    const activeId = draggingId.value;
    const list = listNode();
    if (!activeId || !list) return;
    const rows = [...list.querySelectorAll<HTMLElement>("li[data-id]")];
    const ids = props.items.map((item) => item.id).filter((itemId) => itemId !== activeId);
    let insertAt = 1;
    for (const row of rows) {
      const rowId = row.dataset.id;
      if (!rowId || rowId === activeId) continue;
      const top = layoutTop(row);
      if (ev.clientY < top + row.getBoundingClientRect().height / 2) continue;
      const index = ids.indexOf(rowId);
      if (index >= 0) insertAt = index + 1;
    }
    if (insertAt < 1) insertAt = 1;
    ids.splice(insertAt, 0, activeId);
    const current = props.items.map((item) => item.id).join("|");
    if (ids.join("|") !== current) emit("reorder", ids);
  };

  const end = () => {
    draggingId.value = "";
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
  };

  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
}
</script>

<template>
  <UiModal @click.self="emit('close')">
    <div class="modal status-manage-modal">
      <header class="modal-heading">
        <h2>{{ t("dashboard.status.editTitle") }}</h2>
        <UiButton class="icon-button" size="icon" :tip="t('common.close')" @click="emit('close')">
          <X :size="15" />
        </UiButton>
      </header>
      <div class="modal-body vs-scroll">
        <TransitionGroup ref="listEl" tag="ul" name="ds-reorder" class="status-manage-list">
          <li
            v-for="item in items"
            :key="item.id"
            :data-id="item.id"
            class="status-manage-row"
            :class="{ 'is-fixed': item.fixed, 'is-dragging': item.id === draggingId }"
          >
            <span v-if="item.fixed" class="status-manage-grip is-spacer" aria-hidden="true" />
            <button
              v-else
              type="button"
              class="status-manage-grip"
              :aria-label="t('dashboard.status.drag')"
              @pointerdown="startDrag(item.id, $event)"
            />
            <UiInput
              :model-value="item.locked ? item.name : (drafts[item.id] ?? item.name)"
              :disabled="item.locked"
              @update:model-value="onDraft(item.id, $event)"
              @blur="commit(item.id, item.name)"
              @keydown.enter.prevent="commit(item.id, item.name)"
            />
            <button
              v-if="!item.locked"
              type="button"
              class="req-status-edit"
              @click="emit('remove', item.id)"
            >{{ t("common.delete") }}</button>
          </li>
        </TransitionGroup>
        <form class="status-manage-create" @submit.prevent="submitCreate">
          <UiInput v-model="name.value" :placeholder="t('dashboard.status.addPlaceholder')" />
          <button type="submit" class="req-status-edit" :disabled="!name.value.trim()">{{ t("dashboard.status.add") }}</button>
        </form>
      </div>
      <div class="modal-actions">
        <UiButton @click="emit('close')">{{ t("common.close") }}</UiButton>
      </div>
    </div>
  </UiModal>
</template>
