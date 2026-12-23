<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue";
import type { ConfirmChoice, ConfirmDialogRequest } from "./confirm-dialog";

const props = defineProps<{ request: ConfirmDialogRequest }>();
const emit = defineEmits<{ resolve: [choice: ConfirmChoice, checked: boolean] }>();

const primaryButton = ref<{ $el?: HTMLElement } | null>(null);
const checked = ref(props.request.checkbox?.checked === true);

const message = computed(() =>
  checked.value && props.request.checkbox?.messageWhenChecked
    ? props.request.checkbox.messageWhenChecked
    : props.request.message,
);

function finish(choice: ConfirmChoice) {
  emit("resolve", choice, checked.value);
}

function onKeydown(event: KeyboardEvent) {
  if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    finish("cancel");
}

onMounted(() => {
  void nextTick(() => primaryButton.value?.$el?.focus());
});
</script>

<template>
  <UiModal class="is-confirm" @click.self="finish('cancel')" @keydown="onKeydown">
    <div
      class="modal ui-confirm-dialog"
      role="alertdialog"
      aria-modal="true"
      :aria-label="message"
    >
      <div class="ui-confirm-body">
        <Codicon
          :name="props.request.type === 'warning' ? 'warning' : 'info'"
          class="ui-confirm-icon"
          :class="`is-${props.request.type ?? 'info'}`"
        />
        <div>
          <h2>{{ message }}</h2>
          <p v-if="props.request.detail" class="ui-confirm-detail vs-scroll">{{ props.request.detail }}</p>
          <label v-if="props.request.checkbox" class="check-row ui-confirm-checkbox">
            <input v-model="checked" type="checkbox" class="ui-checkbox" />
            <span>{{ props.request.checkbox.label }}</span>
          </label>
        </div>
      </div>
      <div class="modal-actions">
        <UiButton v-if="props.request.cancel !== false" @click="finish('cancel')">{{ props.request.cancel }}</UiButton>
        <UiButton v-if="props.request.secondary" @click="finish('secondary')">{{ props.request.secondary }}</UiButton>
        <UiButton
          ref="primaryButton"
          :variant="props.request.danger ? 'danger' : 'primary'"
          @click="finish('primary')"
        >
          {{ props.request.primary }}
        </UiButton>
      </div>
    </div>
  </UiModal>
</template>

<style scoped>
.ui-confirm-dialog {
  max-width: 460px;
}

.ui-confirm-body {
  display: flex;
  gap: 12px;
  align-items: flex-start;
}

.ui-confirm-body h2 {
  margin: 0 0 6px;
  font-size: 14px;
  line-height: 1.45;
  white-space: pre-wrap;
  word-break: break-word;
}

.ui-confirm-icon {
  flex: none;
  margin-top: 2px;
  font-size: 20px;
}

.ui-confirm-icon.is-warning {
  color: var(--color-warning);
}

.ui-confirm-icon.is-info {
  color: var(--color-info);
}

.ui-confirm-detail {
  margin: 0;
  white-space: pre-wrap;
  color: var(--color-text-secondary);
  font-size: 12px;
  max-height: 220px;
  overflow: auto;
  word-break: break-all;
}

.ui-confirm-checkbox {
  margin-top: 12px;
}
</style>
