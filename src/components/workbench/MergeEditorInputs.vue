<script setup lang="ts">
import { t } from "../../i18n";

defineProps<{
  current: string;
  incoming: string;
}>();
</script>

<template>
  <div class="merge-editor-inputs">
    <section>
      <header>{{ t("scm.mergeEditor.current") }}</header>
      <pre>{{ current }}</pre>
    </section>
    <section>
      <header>{{ t("scm.mergeEditor.incoming") }}</header>
      <pre>{{ incoming }}</pre>
    </section>
  </div>
  <div class="merge-editor-result-label">{{ t("scm.mergeEditor.result") }}</div>
</template>

<style scoped>
.merge-editor-inputs {
  display: grid;
  grid-template-columns: 1fr 1fr;
  min-height: 0;
  flex: 1 1 42%;
  border-bottom: 1px solid var(--color-border);
}

.merge-editor-inputs section {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}

.merge-editor-inputs section + section {
  border-left: 1px solid var(--color-border);
}

.merge-editor-inputs header,
.merge-editor-result-label {
  flex: none;
  padding: 4px 10px;
  color: var(--color-text-secondary);
  font-size: 11px;
  line-height: 16px;
}

.merge-editor-inputs pre {
  flex: 1 1 auto;
  min-height: 0;
  margin: 0;
  padding: 0 10px 8px;
  overflow: auto;
  white-space: pre-wrap;
  word-break: break-word;
  font-family: var(--font-mono, ui-monospace, monospace);
  font-size: 12px;
  line-height: 1.45;
}

.merge-editor-result-label {
  flex: none;
  border-bottom: 1px solid var(--color-border);
}
</style>
