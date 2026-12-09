<script setup lang="ts">
import { onMounted, ref } from "vue";
import { t } from "../i18n";
import { useRemoteStore } from "../stores/remote";
import { extensionViews } from "../services/extensions";
import type { ExtensionView } from "./slots";

const props = defineProps<{ location: string }>();
const remote = useRemoteStore();
const views = ref<ExtensionView[]>([]);

onMounted(async () => {
  try {
    views.value = await extensionViews(props.location);
  } catch {
    views.value = [];
  }
});
</script>

<template>
  <div v-if="views.length" class="extension-slot">
    <section v-for="view in views" :key="`${view.extId}:${view.viewId}`" class="extension-slot-view">
      <iframe
        v-if="!remote.isRemote"
        :title="view.title"
        :src="view.url"
        sandbox="allow-scripts allow-forms allow-same-origin"
      />
      <iframe
        v-else-if="view.remote && view.remotePath"
        :title="view.title"
        :src="view.remotePath"
        sandbox="allow-scripts allow-forms"
      />
      <p v-else class="extension-slot-placeholder">{{ t("ext.hostOnly") }}</p>
    </section>
  </div>
</template>

<style scoped>
.extension-slot-view iframe {
  width: 100%;
  min-height: 180px;
  border: 0;
  background: transparent;
}
.extension-slot-placeholder {
  margin: 8px 12px;
  opacity: 0.7;
}
</style>
